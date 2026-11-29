use serde::{Deserialize, Serialize};

use crate::delta::StageDelta;
use crate::sermon::SceneId;

/// Explains *why* the state machine emitted deltas or held back (ODD observability).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DecisionReason {
    /// Candidate transition armed; waiting for hysteresis window (~300ms) to confirm.
    HysteresisPending,
    /// Hysteresis window satisfied; transitioned cleanly `N -> N + 1`.
    SceneAdvanced,
    /// Spoken cue belonged to a future scene (`> N + 1`) and was blocked (no-spoiler invariant).
    SpoilerBlocked,
    /// Engine is frozen by preacher; autonomous transitions suppressed.
    FrozenSuppressed,
    /// Spontaneous or cued Bible passage resolved and projected.
    PassageProjected,
    /// Continuous reading advanced to `verse_id + 1`.
    ContinuousVerseAdvanced,
    /// Word aligned within the active passage.
    KeywordHighlighted,
    /// Manual operator action (jump, undo, freeze, clear, theme update).
    ManualOverride,
    /// Transcript chunk did not match any active cue or passage.
    NoMatch,
}

/// Deterministic audit record produced for every engine evaluation step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionTrace {
    pub timestamp_ms: u64,
    pub scene_before: SceneId,
    pub scene_after: SceneId,
    pub reason: DecisionReason,
    pub deltas: Vec<StageDelta>,
}
