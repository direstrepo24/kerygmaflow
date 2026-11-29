//! Core domain models for KerygmaFlow.
//!
//! Rust never draws pixels: it owns only lightweight configuration (`ThemeConfig`),
//! sermon state/cues, compact `StageDelta` events for the thin UniFFI boundary,
//! and ODD (`DecisionTrace`) observability records.

pub mod delta;
pub mod observability;
pub mod sermon;
pub mod theme;

pub use delta::StageDelta;
pub use observability::{DecisionReason, DecisionTrace};
pub use sermon::{Cue, CueKind, KerygmaManifest, Scene, SceneId, SceneMedia, Sermon, VerseId, WordIndex};
pub use theme::{FontFamily, HighlightStyle, TemplateId, TextAlignment, ThemeConfig};
