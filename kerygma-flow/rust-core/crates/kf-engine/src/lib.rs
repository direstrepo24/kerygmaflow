//! Autonomous preaching state machine (`kf-engine`).
//!
//! Enforces:
//! - Strict `N -> N + 1` scene progression (no spoilers).
//! - Configurable hysteresis window (default 300ms) before committing transitions.
//! - Spontaneous & cued Bible passage projection via zero-copy `BibleStore`.
//! - Continuous passage reading (`verse_id + 1`).
//! - Monotonic keyword alignment emitting `StageDelta::HighlightWord(u16)`.
//! - ODD deterministic `DecisionTrace` for every evaluation step.

pub mod align;
pub mod engine;

pub use align::PassageAligner;
pub use engine::{EngineConfig, KerygmaEngine, extract_intent_clause, has_intent_trigger};
