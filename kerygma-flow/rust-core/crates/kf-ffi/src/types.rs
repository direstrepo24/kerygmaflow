use kf_domain::{
    DecisionReason, DecisionTrace, FontFamily, HighlightStyle, StageDelta, TemplateId,
    TextAlignment, ThemeConfig,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiTemplateId {
    CinematicStory,
    ExpositoryEditorial,
    PureMinimal,
    HighContrastStage,
}

impl From<TemplateId> for FfiTemplateId {
    fn from(v: TemplateId) -> Self {
        match v {
            TemplateId::CinematicStory => Self::CinematicStory,
            TemplateId::ExpositoryEditorial => Self::ExpositoryEditorial,
            TemplateId::PureMinimal => Self::PureMinimal,
            TemplateId::HighContrastStage => Self::HighContrastStage,
        }
    }
}

impl From<FfiTemplateId> for TemplateId {
    fn from(v: FfiTemplateId) -> Self {
        match v {
            FfiTemplateId::CinematicStory => Self::CinematicStory,
            FfiTemplateId::ExpositoryEditorial => Self::ExpositoryEditorial,
            FfiTemplateId::PureMinimal => Self::PureMinimal,
            FfiTemplateId::HighContrastStage => Self::HighContrastStage,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiFontFamily {
    EditorialSerif,
    GeometricSans,
    DisplaySerif,
    ClassicSans,
}

impl From<FontFamily> for FfiFontFamily {
    fn from(v: FontFamily) -> Self {
        match v {
            FontFamily::EditorialSerif => Self::EditorialSerif,
            FontFamily::GeometricSans => Self::GeometricSans,
            FontFamily::DisplaySerif => Self::DisplaySerif,
            FontFamily::ClassicSans => Self::ClassicSans,
        }
    }
}

impl From<FfiFontFamily> for FontFamily {
    fn from(v: FfiFontFamily) -> Self {
        match v {
            FfiFontFamily::EditorialSerif => Self::EditorialSerif,
            FfiFontFamily::GeometricSans => Self::GeometricSans,
            FfiFontFamily::DisplaySerif => Self::DisplaySerif,
            FfiFontFamily::ClassicSans => Self::ClassicSans,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiTextAlignment {
    Left,
    Center,
    Right,
}

impl From<TextAlignment> for FfiTextAlignment {
    fn from(v: TextAlignment) -> Self {
        match v {
            TextAlignment::Left => Self::Left,
            TextAlignment::Center => Self::Center,
            TextAlignment::Right => Self::Right,
        }
    }
}

impl From<FfiTextAlignment> for TextAlignment {
    fn from(v: FfiTextAlignment) -> Self {
        match v {
            FfiTextAlignment::Left => Self::Left,
            FfiTextAlignment::Center => Self::Center,
            FfiTextAlignment::Right => Self::Right,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiHighlightStyle {
    UnderlineAnimated,
    WarmGlow,
    FocusDim,
}

impl From<HighlightStyle> for FfiHighlightStyle {
    fn from(v: HighlightStyle) -> Self {
        match v {
            HighlightStyle::UnderlineAnimated => Self::UnderlineAnimated,
            HighlightStyle::WarmGlow => Self::WarmGlow,
            HighlightStyle::FocusDim => Self::FocusDim,
        }
    }
}

impl From<FfiHighlightStyle> for HighlightStyle {
    fn from(v: FfiHighlightStyle) -> Self {
        match v {
            FfiHighlightStyle::UnderlineAnimated => Self::UnderlineAnimated,
            FfiHighlightStyle::WarmGlow => Self::WarmGlow,
            FfiHighlightStyle::FocusDim => Self::FocusDim,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct FfiThemeConfig {
    pub template_id: FfiTemplateId,
    pub font_family: FfiFontFamily,
    pub font_scale: f32,
    pub line_height: f32,
    pub safe_margin: f32,
    pub alignment: FfiTextAlignment,
    pub highlight_style: FfiHighlightStyle,
}

impl From<ThemeConfig> for FfiThemeConfig {
    fn from(t: ThemeConfig) -> Self {
        Self {
            template_id: t.template_id.into(),
            font_family: t.font_family.into(),
            font_scale: t.font_scale,
            line_height: t.line_height,
            safe_margin: t.safe_margin,
            alignment: t.alignment.into(),
            highlight_style: t.highlight_style.into(),
        }
    }
}

impl From<FfiThemeConfig> for ThemeConfig {
    fn from(t: FfiThemeConfig) -> Self {
        ThemeConfig {
            font_scale: t.font_scale,
            line_height: t.line_height,
            safe_margin: t.safe_margin,
            template_id: t.template_id.into(),
            font_family: t.font_family.into(),
            alignment: t.alignment.into(),
            highlight_style: t.highlight_style.into(),
        }
        .sanitized()
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum FfiStageDelta {
    JumpToScene { scene_id: u32 },
    HighlightWord { word_index: u16 },
    ShowPassage { start_id: u32, end_id: u32 },
    UpdateTheme { theme: FfiThemeConfig },
    ClearOverlay,
    Freeze { frozen: bool },
}

impl From<StageDelta> for FfiStageDelta {
    fn from(d: StageDelta) -> Self {
        match d {
            StageDelta::JumpToScene(scene_id) => Self::JumpToScene { scene_id },
            StageDelta::HighlightWord(word_index) => Self::HighlightWord { word_index },
            StageDelta::ShowPassage { start_id, end_id } => Self::ShowPassage { start_id, end_id },
            StageDelta::UpdateTheme(theme) => Self::UpdateTheme {
                theme: theme.into(),
            },
            StageDelta::ClearOverlay => Self::ClearOverlay,
            StageDelta::Freeze(frozen) => Self::Freeze { frozen },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDecisionReason {
    HysteresisPending,
    SceneAdvanced,
    SpoilerBlocked,
    FrozenSuppressed,
    PassageProjected,
    ContinuousVerseAdvanced,
    KeywordHighlighted,
    ManualOverride,
    NoMatch,
}

impl From<DecisionReason> for FfiDecisionReason {
    fn from(r: DecisionReason) -> Self {
        match r {
            DecisionReason::HysteresisPending => Self::HysteresisPending,
            DecisionReason::SceneAdvanced => Self::SceneAdvanced,
            DecisionReason::SpoilerBlocked => Self::SpoilerBlocked,
            DecisionReason::FrozenSuppressed => Self::FrozenSuppressed,
            DecisionReason::PassageProjected => Self::PassageProjected,
            DecisionReason::ContinuousVerseAdvanced => Self::ContinuousVerseAdvanced,
            DecisionReason::KeywordHighlighted => Self::KeywordHighlighted,
            DecisionReason::ManualOverride => Self::ManualOverride,
            DecisionReason::NoMatch => Self::NoMatch,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiDecisionTrace {
    pub timestamp_ms: u64,
    pub scene_before: u32,
    pub scene_after: u32,
    pub reason: FfiDecisionReason,
    pub deltas: Vec<FfiStageDelta>,
}

impl From<DecisionTrace> for FfiDecisionTrace {
    fn from(t: DecisionTrace) -> Self {
        Self {
            timestamp_ms: t.timestamp_ms,
            scene_before: t.scene_before,
            scene_after: t.scene_after,
            reason: t.reason.into(),
            deltas: t.deltas.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiVerse {
    pub id: u32,
    pub book_name: String,
    pub chapter: u16,
    pub verse: u16,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSceneSummary {
    pub index: u32,
    pub title: String,
    pub media_kind: String,
    pub subtitle: String,
    pub image_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiLiveSnapshot {
    pub is_listening: bool,
    pub mic_level_rms: f32,
    pub last_transcript: Option<String>,
    pub new_traces: Vec<FfiDecisionTrace>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiThemePreset {
    pub name: String,
    pub theme: FfiThemeConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiStageServerInfo {
    pub url: String,
    pub port: u16,
    pub qr_size: u32,
    pub qr_modules: Vec<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiVerseSuggestion {
    pub start_id: u32,
    pub end_id: u32,
    pub reference_label: String,
    pub preview_text: String,
    pub in_sermon: bool,
}
