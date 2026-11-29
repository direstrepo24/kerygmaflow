use serde::{Deserialize, Serialize};

use crate::sermon::{SceneId, VerseId, WordIndex};
use crate::theme::ThemeConfig;

/// Ultra-thin event emitted by the Rust Core across UniFFI / WebSocket.
///
/// No pixel buffers or large strings ever cross the boundary.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum StageDelta {
    /// Transitions the stage to a specific preloaded scene index.
    JumpToScene(SceneId),
    /// Highlights a specific word index (0-based) within the active passage or slide.
    HighlightWord(WordIndex),
    /// Displays an O(1) contiguous slice of verses `[start_id..=end_id]` from `.kfb`.
    ShowPassage { start_id: VerseId, end_id: VerseId },
    /// Updates the active visual theme (template, font, scale, margins, highlight style).
    UpdateTheme(ThemeConfig),
    /// Clears any scripture or lower-third overlay while keeping the base scene.
    ClearOverlay,
    /// Freezes or unfreezes autonomous stage progression (preacher safety latch).
    Freeze(bool),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_delta_remains_ultra_compact() {
        // ThemeConfig is 16 bytes + 4 bytes discriminant/alignment = 20 bytes max.
        assert!(
            core::mem::size_of::<StageDelta>() <= 24,
            "StageDelta grew unexpectedly to {} bytes",
            core::mem::size_of::<StageDelta>()
        );
    }
}
