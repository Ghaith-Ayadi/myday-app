//! Myday's core, shared by the Mac and iPhone apps. Pure logic: no clocks, no OS calls, no
//! database. The apps read rows, hand them here, and show what comes back.
//!
//! - [`model`]: categories, windows, events, labels.
//! - [`rules`]: rule conditions and the ordered rule set.
//! - [`catalog`]: the shipped list of apps and sites with their usual category.
//! - [`classifier`]: the per-user classifier (F2a) that learns from every fix.
//! - [`label`]: the label cascade, your edit > rule > AI > learned > catalog.
//! - [`merge`]: windows into sessions, distractions, breaks and day-parts.
//! - [`day`]: the 24 h day: ribbon, lanes and totals.
//! - [`calls`]: calls that went on through a quiet keyboard, found from their windows.
//! - [`quick_check`]: which unsure blocks to ask about, with four likely answers.
//! - [`contribute`]: the data contribution file (CSV and instructions) and the card deck picker.
//! - [`sync`]: encrypted append-only change files.
//! - [`anonymize`]: scrubbing before anything leaves the device (Pro gateway).

pub mod anonymize;
pub mod calls;
pub mod catalog;
pub mod classifier;
pub mod contribute;
pub mod day;
pub mod intent;
pub mod label;
pub mod matcher_v3;
pub mod merge;
pub mod model;
pub mod rules;
pub mod sync;
pub mod wearables;
pub mod quick_check;

pub use model::*;
