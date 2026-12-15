//! The per-user classifier ("F2a" in the benchmark): logistic regression on hashed character
//! n-grams of a window's fields, trained on the user's own fixes, plus an exact memory of them.
//! It retrains in milliseconds, so every fix counts at once. Nothing here leaves the device.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

const DIM: usize = 1 << 16;

/// One fix: you said this window is `category` (and `project`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fix {
    pub key: String,
    pub text: String,
    pub category: String,
    pub project: Option<String>,
    /// Seconds of time the fix covered; longer fixes weigh more.
    pub secs: f64,
}

fn fnv(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for b in bytes {
        h ^= *b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

/// Character 2-4-grams inside word boundaries (like scikit-learn's `char_wb`), hashed and
/// L2-normalized.
pub fn features(text: &str) -> Vec<(usize, f32)> {
    let mut counts: HashMap<usize, f32> = HashMap::new();
    for word in text.to_lowercase().split_whitespace() {
        let padded: Vec<char> = std::iter::once(' ').chain(word.chars()).chain(std::iter::once(' ')).collect();
        for n in 2..=4 {
            if padded.len() < n {
                continue;
            }
            for w in padded.windows(n) {
                let s: String = w.iter().collect();
                *counts.entry(fnv(s.as_bytes()) as usize % DIM).or_default() += 1.0;
            }
        }
    }
    let norm = counts.values().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
    counts.into_iter().map(|(i, v)| (i, v / norm)).collect()
}

/// Multinomial logistic regression trained with plain gradient descent on sparse features.
#[derive(Debug, Clone, Default)]
pub struct Model {
    pub classes: Vec<String>,
    weights: Vec<Vec<f32>>,
    bias: Vec<f32>,
}

impl Model {
    pub fn fit(examples: &[(String, String, f64)]) -> Model {
        let mut classes: Vec<String> = examples.iter().map(|e| e.1.clone()).collect();
        classes.sort();
        classes.dedup();
        if classes.len() < 2 {
            return Model { classes, weights: Vec::new(), bias: Vec::new() };
        }
        let k = classes.len();
        let xs: Vec<Vec<(usize, f32)>> = examples.iter().map(|e| features(&e.0)).collect();
        let ys: Vec<usize> = examples.iter().map(|e| classes.iter().position(|c| *c == e.1).unwrap()).collect();
        let ws: Vec<f32> = examples.iter().map(|e| (e.2.max(0.0).ln_1p() as f32).max(0.1)).collect();
        let wsum: f32 = ws.iter().sum::<f32>().max(1e-6);
        let mut weights = vec![vec![0f32; DIM]; k];
        let mut bias = vec![0f32; k];
        // Weak L2 (C=4 in the benchmark); a fixed learning rate is enough for a few hundred rows.
        let lr = 2.0f32;
        let l2 = 1.0 / (4.0 * wsum);
        for _epoch in 0..60 {
            for (i, x) in xs.iter().enumerate() {
                let p = softmax(&scores(&weights, &bias, x));
                let step = lr * ws[i] / wsum * xs.len() as f32 / 8.0;
                for c in 0..k {
                    let g = p[c] - if c == ys[i] { 1.0 } else { 0.0 };
                    for &(j, v) in x {
                        let w = &mut weights[c][j];
                        *w -= step * (g * v + l2 * *w);
                    }
                    bias[c] -= step * g * 0.1;
                }
            }
        }
        Model { classes, weights, bias }
    }

    /// Every class with its probability, likeliest first.
    pub fn ranked(&self, text: &str) -> Vec<(String, f64)> {
        if self.classes.is_empty() {
            return Vec::new();
        }
        if self.weights.is_empty() {
            return vec![(self.classes[0].clone(), 0.6)];
        }
        let p = softmax(&scores(&self.weights, &self.bias, &features(text)));
        let mut out: Vec<(String, f64)> = self.classes.iter().cloned().zip(p.into_iter().map(|v| v as f64)).collect();
        out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    pub fn predict(&self, text: &str) -> Option<(String, f64)> {
        self.ranked(text).into_iter().next()
    }

    /// True once there are at least two classes to tell apart.
    pub fn trained(&self) -> bool {
        !self.weights.is_empty()
    }
}

fn scores(weights: &[Vec<f32>], bias: &[f32], x: &[(usize, f32)]) -> Vec<f32> {
    weights.iter().zip(bias).map(|(w, b)| b + x.iter().map(|&(j, v)| w[j] * v).sum::<f32>()).collect()
}

fn softmax(s: &[f32]) -> Vec<f32> {
    let m = s.iter().cloned().fold(f32::MIN, f32::max);
    let e: Vec<f32> = s.iter().map(|v| (v - m).exp()).collect();
    let sum: f32 = e.iter().sum();
    e.into_iter().map(|v| v / sum).collect()
}

/// Everything learned from fixes: exact memory, a category model and a project model.
#[derive(Debug, Clone, Default)]
pub struct Learner {
    pub memory: HashMap<String, (String, Option<String>)>,
    pub category: Model,
    pub project: Model,
    pub fixes: usize,
}

impl Learner {
    /// Later fixes win in the memory.
    pub fn train(fixes: &[Fix]) -> Learner {
        let mut memory = HashMap::new();
        for f in fixes {
            memory.insert(f.key.clone(), (f.category.clone(), f.project.clone()));
        }
        let cat: Vec<(String, String, f64)> = fixes.iter().map(|f| (f.text.clone(), f.category.clone(), f.secs)).collect();
        let proj: Vec<(String, String, f64)> = fixes
            .iter()
            .filter(|f| f.category == crate::model::cat::WORK)
            .map(|f| (f.text.clone(), f.project.clone().unwrap_or_else(|| "none".into()), f.secs))
            .collect();
        Learner { memory, category: Model::fit(&cat), project: Model::fit(&proj), fixes: fixes.len() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix(text: &str, cat: &str, proj: Option<&str>) -> Fix {
        Fix { key: text.into(), text: text.into(), category: cat.into(), project: proj.map(Into::into), secs: 600.0 }
    }

    #[test]
    fn learns_work_and_play_from_a_few_fixes() {
        let fixes = vec![
            fix("app=chrome dom=youtube.com | Claude Code hooks explained", "work", Some("Myday")),
            fix("app=chrome dom=youtube.com | Claude Code subagents tutorial", "work", Some("Myday")),
            fix("app=chrome dom=youtube.com | NBA highlights Lakers Celtics", "play", None),
            fix("app=chrome dom=youtube.com | NBA top 10 plays of the night", "play", None),
            fix("app=chrome dom=temu.com | Temu shopping cart", "other", None),
        ];
        let l = Learner::train(&fixes);
        assert!(l.category.trained());
        let (c, p) = l.category.predict("app=chrome dom=youtube.com | Claude Code MCP servers").unwrap();
        assert_eq!(c, "work", "p={p}");
        let (c, _) = l.category.predict("app=chrome dom=youtube.com | NBA finals highlights").unwrap();
        assert_eq!(c, "play");
        assert_eq!(l.category.ranked("x").len(), 3);
    }

    #[test]
    fn one_class_is_a_weak_guess() {
        let l = Learner::train(&[fix("a", "work", Some("X"))]);
        assert!(!l.category.trained());
        assert_eq!(l.category.predict("anything"), Some(("work".into(), 0.6)));
    }
}
