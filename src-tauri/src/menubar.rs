//! The menu bar icon: the Dome (brand/dome/menubar/dome-menubar-template.svg), a solid dome with two
//! slots cut from the bottom. Template style is black and macOS tints it; Color style is the brand
//! orange. It is static: it no longer fills through the day.
//!
//! After an update with notes the user has not seen, an orange dot sits on the Dome's top right
//! corner (What's new). A template image can only be one colour, so the icon with the dot is a
//! colour image, drawn in the menu bar's own text colour (`dark` menu bar: white, else black).

use myday_core::day::Segment;

/// The Dome, in the brand's viewBox "20 22 60 56".
const DOME: &str = "M22,76 L22,52 A28,28 0 0 1 78,52 L78,76 L63.2,76 L63.2,51 A3.8,3.8 0 0 0 55.6,51 L55.6,76 L44.4,76 L44.4,51 A3.8,3.8 0 0 0 36.8,51 L36.8,76 Z";
const BRAND_ORANGE: &str = "#FF6A1A";
/// The tray image, square (22 pt at 2x).
const SIZE: u32 = 44;

/// The main category of each hour of the day so far (None for hours to come or with no data).
pub fn hours(ribbon: &[Segment], day_start: i64, now: i64) -> [Option<String>; 24] {
    let mut out: [Option<String>; 24] = Default::default();
    for (h, slot) in out.iter_mut().enumerate() {
        let (a, b) = (day_start + h as i64 * 3_600_000, day_start + (h as i64 + 1) * 3_600_000);
        if a > now {
            break;
        }
        let mut best: Option<(&str, i64)> = None;
        let mut totals: Vec<(&str, i64)> = Vec::new();
        for s in ribbon {
            let ms = s.end.min(b) - s.start.max(a);
            if ms <= 0 {
                continue;
            }
            match totals.iter_mut().find(|t| t.0 == s.category) {
                Some(t) => t.1 += ms,
                None => totals.push((&s.category, ms)),
            }
        }
        for t in totals {
            if best.is_none_or(|b| t.1 > b.1) {
                best = Some(t);
            }
        }
        *slot = best.map(|b| b.0.to_string());
    }
    out
}

/// The What's new dot: centre and radius, and the gap cut around it, in the Dome's units.
const DOT: (f32, f32, f32, f32) = (76.0, 25.5, 8.5, 13.0);

/// The icon's SVG. `color`: false for the monochrome template (macOS tints it), true for the orange
/// Dome. The hours are no longer drawn; the arguments stay so callers need not change.
pub fn svg(hours: &[Option<String>; 24], current_hour: usize, color: bool) -> String {
    svg_with_dot(hours, current_hour, color, None)
}

/// `svg` with the What's new dot when `dot` is Some(the menu bar is dark). With the dot the icon is
/// not a template, so a monochrome Dome takes the menu bar's text colour itself.
pub fn svg_with_dot(_hours: &[Option<String>; 24], _current_hour: usize, color: bool, dot: Option<bool>) -> String {
    let fill = match (color, dot) {
        (true, _) => BRAND_ORANGE,
        (false, Some(true)) => "#FFFFFF",
        (false, _) => "#000000",
    };
    // macOS draws template icons slightly see-through; match it when drawing the colour ourselves.
    let opacity = if !color && dot.is_some() { r#" fill-opacity="0.88""# } else { "" };
    // A square around the dome (60 x 56 units, centred on 50,49) sized so the dome is 34 px tall
    // in 44, like brand/dome/menubar/dome-menubar-template@2x.png.
    let Some(_) = dot else {
        return format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="13.75 12.75 72.5 72.5" width="44" height="44"><path d="{DOME}" fill="{fill}"/></svg>"#);
    };
    let (cx, cy, r, gap) = DOT;
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="13.75 12.75 72.5 72.5" width="44" height="44"><defs><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="100" height="100"><rect x="0" y="0" width="100" height="100" fill="#fff"/><circle cx="{cx}" cy="{cy}" r="{gap}" fill="#000"/></mask></defs><path d="{DOME}" fill="{fill}"{opacity} mask="url(#m)"/><circle cx="{cx}" cy="{cy}" r="{r}" fill="{BRAND_ORANGE}"/></svg>"##
    )
}

/// Renders the SVG to RGBA pixels, `SIZE` square.
pub fn render(svg: &str) -> Option<(Vec<u8>, u32, u32)> {
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(SIZE, SIZE)?;
    let scale = SIZE as f32 / tree.size().width();
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // tiny-skia stores premultiplied RGBA; the tray wants straight alpha.
    let mut px = pixmap.take();
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Some((px, SIZE, SIZE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_and_dome() {
        let ribbon = vec![
            Segment { start: 0, end: 8 * 3_600_000, category: "sleep".into(), label: String::new(), estimated: false, detail: None, ..Default::default() },
            Segment { start: 8 * 3_600_000, end: 10 * 3_600_000, category: "work".into(), label: String::new(), estimated: false, detail: None, ..Default::default() },
        ];
        let h = hours(&ribbon, 0, 9 * 3_600_000 + 1);
        assert_eq!(h[0].as_deref(), Some("sleep"));
        assert_eq!(h[9].as_deref(), Some("work"));
        assert_eq!(h[10], None);
        assert!(svg(&h, 9, true).contains(BRAND_ORANGE));
        assert!(svg(&h, 9, false).contains("#000000"));
        let (px, w, _) = render(&svg(&h, 9, false)).unwrap();
        assert_eq!(px.len(), (w * w * 4) as usize);
        assert!(px.chunks_exact(4).any(|p| p[3] > 200));
        // The slots are cut out: the bottom middle of the left slot is transparent.
        let (x, y) = ((40.6 - 13.75) / 72.5 * 44.0, (70.0 - 12.75) / 72.5 * 44.0);
        assert_eq!(px[((y as u32 * w + x as u32) * 4 + 3) as usize], 0);
        assert!(!svg(&h, 9, false).contains(BRAND_ORANGE));
    }

    #[test]
    fn whats_new_dot() {
        let h: [Option<String>; 24] = Default::default();
        let at = |px: &[u8], w: u32, ux: f32, uy: f32| {
            let (x, y) = (((ux - 13.75) / 72.5 * 44.0) as u32, ((uy - 12.75) / 72.5 * 44.0) as u32);
            let i = ((y * w + x) * 4) as usize;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        let (cx, cy, _, _) = DOT;
        for dark in [false, true] {
            let (px, w, _) = render(&svg_with_dot(&h, 0, false, Some(dark))).unwrap();
            // The dot is brand orange.
            assert_eq!(at(&px, w, cx, cy), [0xFF, 0x6A, 0x1A, 255]);
            // A gap separates it from the Dome.
            assert_eq!(at(&px, w, cx - 9.0, cy + 6.0)[3], 0);
            // The Dome takes the menu bar's text colour.
            let body = at(&px, w, 30.0, 60.0);
            assert!(body[3] > 200);
            assert_eq!(body[0], if dark { 255 } else { 0 });
        }
        // The orange Dome keeps its dot.
        assert!(svg_with_dot(&h, 0, true, Some(false)).matches(BRAND_ORANGE).count() == 2);
    }
}
