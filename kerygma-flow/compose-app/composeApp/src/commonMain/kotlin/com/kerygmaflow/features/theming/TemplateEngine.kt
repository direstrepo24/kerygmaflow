package com.kerygmaflow.features.theming

import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import com.kerygmaflow.model.AlignmentKind
import com.kerygmaflow.model.FontKind
import com.kerygmaflow.model.TemplateKind
import com.kerygmaflow.model.ThemeUiConfig

/**
 * Resolved visual tokens for each of the 4 KerygmaFlow stage templates.
 */
data class StagePalette(
    val backgroundBrush: Brush,
    val textColor: Color,
    val dimmedTextColor: Color,
    val referenceColor: Color,
    val verseNumberColor: Color,
    val highlightColor: Color,
    val highlightBgColor: Color,
    val accentLineColor: Color,
    val textShadow: Shadow?
)

object TemplateEngine {

    fun paletteFor(template: TemplateKind): StagePalette = when (template) {
        TemplateKind.CinematicStory -> StagePalette(
            backgroundBrush = Brush.radialGradient(
                colors = listOf(Color(0xFF1A202E), Color(0xFF0B0E14), Color(0xFF05070B)),
                radius = 1200f
            ),
            textColor = Color(0xFFF5F1E8),
            dimmedTextColor = Color(0x66F5F1E8),
            referenceColor = Color(0xFFE2B659),
            verseNumberColor = Color(0x99E2B659),
            highlightColor = Color(0xFFF7C96B),
            highlightBgColor = Color(0x2EF5B942),
            accentLineColor = Color(0x80E2B659),
            textShadow = Shadow(color = Color(0xAA000000), offset = Offset(0f, 3f), blurRadius = 12f)
        )

        TemplateKind.ExpositoryEditorial -> StagePalette(
            backgroundBrush = Brush.verticalGradient(
                colors = listOf(Color(0xFFF8F4EC), Color(0xFFF1EADF))
            ),
            textColor = Color(0xFF1E2229),
            dimmedTextColor = Color(0x591E2229),
            referenceColor = Color(0xFF7B4B2A),
            verseNumberColor = Color(0xFF9A6B4A),
            highlightColor = Color(0xFF8C3B16),
            highlightBgColor = Color(0x28D4873B),
            accentLineColor = Color(0x4D7B4B2A),
            textShadow = null
        )

        TemplateKind.PureMinimal -> StagePalette(
            backgroundBrush = Brush.verticalGradient(
                colors = listOf(Color(0xFF000000), Color(0xFF000000))
            ),
            textColor = Color(0xFFFFFFFF),
            dimmedTextColor = Color(0x4DFFFFFF),
            referenceColor = Color(0xB3FFFFFF),
            verseNumberColor = Color(0x80FFFFFF),
            highlightColor = Color(0xFFFFFFFF),
            highlightBgColor = Color(0x33FFFFFF),
            accentLineColor = Color(0x4DFFFFFF),
            textShadow = null
        )

        TemplateKind.HighContrastStage -> StagePalette(
            backgroundBrush = Brush.verticalGradient(
                colors = listOf(Color(0xFF07090D), Color(0xFF0F131C))
            ),
            textColor = Color(0xFFFFFFFF),
            dimmedTextColor = Color(0x59FFFFFF),
            referenceColor = Color(0xFFFFE047),
            verseNumberColor = Color(0xCCFFE047),
            highlightColor = Color(0xFFFFE047),
            highlightBgColor = Color(0x3DFFE047),
            accentLineColor = Color(0xCCFFE047),
            textShadow = Shadow(color = Color(0xEE000000), offset = Offset(0f, 4f), blurRadius = 10f)
        )
    }

    fun resolveFontFamily(font: FontKind): FontFamily = when (font) {
        FontKind.EditorialSerif -> FontFamily.Serif
        FontKind.GeometricSans -> FontFamily.SansSerif
        FontKind.DisplaySerif -> FontFamily.Serif
        FontKind.ClassicSans -> FontFamily.SansSerif
    }

    fun resolveAlignment(alignment: AlignmentKind): TextAlign = when (alignment) {
        AlignmentKind.Left -> TextAlign.Start
        AlignmentKind.Center -> TextAlign.Center
        AlignmentKind.Right -> TextAlign.End
    }

    /**
     * Auto-fit typography scale for short single verses vs. longer multi-verse passages.
     */
    fun computeAutoFitFontSp(wordCount: Int, theme: ThemeUiConfig): Float {
        val baseSp = when {
            wordCount <= 18 -> 44f
            wordCount <= 35 -> 36f
            wordCount <= 60 -> 29f
            wordCount <= 95 -> 24f
            else -> 20f
        }
        return (baseSp * theme.fontScale).coerceIn(16f, 76f)
    }
}
