use serde::{Deserialize, Serialize};

use crate::theme::ThemeConfig;

pub type SceneId = u32;
pub type VerseId = u32;
pub type WordIndex = u16;

/// Visual content bound to a sermon scene.
/// Images are referenced only by `asset_key` and preloaded once into GPU/UMA by CMP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SceneMedia {
    Blank,
    TitleCard {
        title: String,
        subtitle: Option<String>,
    },
    ImageAsset {
        asset_key: String,
        vignette: f32,
    },
    Passage {
        start_id: VerseId,
        end_id: VerseId,
        /// Optional curated keywords to emphasize while the preacher reads.
        keywords: Vec<String>,
    },
}

/// Trigger conditions that can advance from scene `N` to `N + 1`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CueKind {
    /// Spoken phrase cue (normalized substring / token match).
    TriggerPhrase(String),
    /// Explicit scripture reference or range cue.
    ScriptureRef { start_id: VerseId, end_id: VerseId },
    /// Ordered keywords that confirm the speaker has arrived at this scene.
    KeywordSequence(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub id: u32,
    pub kind: CueKind,
    /// Minimum STT/matching confidence required (0.0..=1.0).
    pub min_confidence: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub index: SceneId,
    pub title: String,
    pub media: SceneMedia,
    pub cues: Vec<Cue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sermon {
    pub id: String,
    pub title: String,
    pub speaker: String,
    pub default_theme: ThemeConfig,
    pub scenes: Vec<Scene>,
}

/// Package manifest stored inside a `.kerygma` bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KerygmaManifest {
    pub format_version: u16,
    pub sermon_id: String,
    pub asset_keys: Vec<String>,
    pub checksum_sha256: String,
}
