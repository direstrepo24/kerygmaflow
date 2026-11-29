use serde::{Deserialize, Serialize};

/// Base visual templates rendered by Compose Multiplatform (Skia/Metal/Vulkan).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TemplateId {
    /// Deep dark background, full-bleed image with soft vignette, editorial Serif, warm gold highlight.
    CinematicStory = 0,
    /// Cream/paper or soft slate background, clean hierarchy for multi-verse passages.
    ExpositoryEditorial = 1,
    /// Pure black/white high-impact layout with zero distractions.
    PureMinimal = 2,
    /// Maximum legibility for bright auditoriums with aggressive type scale and soft shadows.
    HighContrastStage = 3,
}

/// Embedded font family keys resolved by Compose Multiplatform resources.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontFamily {
    EditorialSerif = 0,
    GeometricSans = 1,
    DisplaySerif = 2,
    ClassicSans = 3,
}

/// Text alignment for stage typography.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextAlignment {
    Left = 0,
    Center = 1,
    Right = 2,
}

/// Keyword highlight animation style rendered on the stage.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HighlightStyle {
    /// Animated underline beneath active keywords.
    UnderlineAnimated = 0,
    /// Warm amber/gold color glow on active keywords.
    WarmGlow = 1,
    /// Dims non-highlighted words so the active phrase stands out (*focus dim*).
    FocusDim = 2,
}

/// Lightweight theme configuration persisted in `redb` and synced via `StageDelta`.
///
/// Exactly 16 bytes in memory (`3 * f32 + 4 * u8`) to keep the UniFFI boundary ultra-thin.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ThemeConfig {
    /// Base font scale multiplier (clamped to 0.5..=2.5).
    pub font_scale: f32,
    /// Line height multiplier (clamped to 1.0..=2.2).
    pub line_height: f32,
    /// Overscan safe margin ratio per side (clamped to 0.0..=0.20).
    pub safe_margin: f32,
    pub template_id: TemplateId,
    pub font_family: FontFamily,
    pub alignment: TextAlignment,
    pub highlight_style: HighlightStyle,
}

impl ThemeConfig {
    /// Returns the curated default configuration for one of the 4 base templates.
    pub const fn for_template(template_id: TemplateId) -> Self {
        match template_id {
            TemplateId::CinematicStory => Self {
                font_scale: 1.05,
                line_height: 1.45,
                safe_margin: 0.07,
                template_id,
                font_family: FontFamily::EditorialSerif,
                alignment: TextAlignment::Center,
                highlight_style: HighlightStyle::WarmGlow,
            },
            TemplateId::ExpositoryEditorial => Self {
                font_scale: 0.95,
                line_height: 1.55,
                safe_margin: 0.08,
                template_id,
                font_family: FontFamily::EditorialSerif,
                alignment: TextAlignment::Left,
                highlight_style: HighlightStyle::FocusDim,
            },
            TemplateId::PureMinimal => Self {
                font_scale: 1.0,
                line_height: 1.40,
                safe_margin: 0.09,
                template_id,
                font_family: FontFamily::GeometricSans,
                alignment: TextAlignment::Center,
                highlight_style: HighlightStyle::UnderlineAnimated,
            },
            TemplateId::HighContrastStage => Self {
                font_scale: 1.25,
                line_height: 1.35,
                safe_margin: 0.06,
                template_id,
                font_family: FontFamily::GeometricSans,
                alignment: TextAlignment::Center,
                highlight_style: HighlightStyle::WarmGlow,
            },
        }
    }

    /// Clamps numeric fields into safe visual bounds.
    pub fn sanitized(mut self) -> Self {
        self.font_scale = self.font_scale.clamp(0.5, 2.5);
        self.line_height = self.line_height.clamp(1.0, 2.2);
        self.safe_margin = self.safe_margin.clamp(0.0, 0.20);
        self
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self::for_template(TemplateId::CinematicStory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_config_is_compact_16_bytes() {
        assert_eq!(core::mem::size_of::<ThemeConfig>(), 16);
    }

    #[test]
    fn theme_config_sanitizes_out_of_range_values() {
        let mut cfg = ThemeConfig::for_template(TemplateId::ExpositoryEditorial);
        cfg.font_scale = 9.0;
        cfg.line_height = 0.2;
        cfg.safe_margin = 0.9;
        let clean = cfg.sanitized();
        assert_eq!(clean.font_scale, 2.5);
        assert_eq!(clean.line_height, 1.0);
        assert_eq!(clean.safe_margin, 0.20);
    }
}
