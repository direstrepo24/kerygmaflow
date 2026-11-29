package com.kerygmaflow.features.stage

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.BaselineShift
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.kerygmaflow.features.theming.StagePalette
import com.kerygmaflow.features.theming.TemplateEngine
import com.kerygmaflow.model.*

/**
 * Clean 16:9 audience canvas (zero UI chrome, ready for Zoom/OBS/External Display).
 */
@Composable
fun AudienceStage(
    state: StageState,
    imageLoader: (String) -> ImageBitmap? = { null },
    modifier: Modifier = Modifier
) {
    val palette = TemplateEngine.paletteFor(state.theme.template)
    val fontFamily = TemplateEngine.resolveFontFamily(state.theme.fontFamily)
    val textAlign = TemplateEngine.resolveAlignment(state.theme.alignment)

    BoxWithConstraints(
        modifier = modifier
            .fillMaxSize()
            .background(palette.backgroundBrush)
    ) {
        val horizontalPadding = maxWidth * state.theme.safeMargin
        val verticalPadding = maxHeight * state.theme.safeMargin

        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = horizontalPadding, vertical = verticalPadding),
            contentAlignment = when (state.theme.alignment) {
                AlignmentKind.Left -> Alignment.CenterStart
                AlignmentKind.Center -> Alignment.Center
                AlignmentKind.Right -> Alignment.CenterEnd
            }
        ) {
            val stageKey = Pair(state.currentSceneIndex, state.activePassage?.let { it.startId to it.endId })

            Crossfade(
                targetState = stageKey,
                animationSpec = tween(durationMillis = 380),
                label = "StageCrossfade"
            ) {
                val passage = state.activePassage
                if (passage != null && passage.verses.isNotEmpty()) {
                    PassageStageView(
                        passage = passage,
                        highlightedWords = state.highlightedWords,
                        theme = state.theme,
                        palette = palette,
                        translation = state.translation
                    )
                } else {
                    val scene = state.scenes.getOrNull(state.currentSceneIndex)
                    val imgPath = scene?.imagePath
                    val bitmap = remember(imgPath) { imgPath?.let(imageLoader) }
                    if (bitmap != null) {
                        Box(
                            modifier = Modifier.fillMaxSize().background(Color.Black),
                            contentAlignment = Alignment.Center
                        ) {
                            Image(
                                bitmap = bitmap,
                                contentDescription = scene?.title ?: "Slide",
                                contentScale = ContentScale.Fit,
                                modifier = Modifier.fillMaxSize()
                            )
                        }
                    } else {
                        TitleSceneView(
                            title = scene?.title ?: "KerygmaFlow",
                            subtitle = scene?.subtitle ?: "Listo para escuchar",
                            theme = state.theme,
                            palette = palette,
                            fontFamily = fontFamily,
                            textAlign = textAlign
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun TitleSceneView(
    title: String,
    subtitle: String,
    theme: ThemeUiConfig,
    palette: StagePalette,
    fontFamily: androidx.compose.ui.text.font.FontFamily,
    textAlign: androidx.compose.ui.text.style.TextAlign
) {
    Column(
        modifier = Modifier.fillMaxWidth(),
        horizontalAlignment = when (theme.alignment) {
            AlignmentKind.Left -> Alignment.Start
            AlignmentKind.Center -> Alignment.CenterHorizontally
            AlignmentKind.Right -> Alignment.End
        },
        verticalArrangement = Arrangement.spacedBy(18.dp)
    ) {
        Text(
            text = title,
            style = TextStyle(
                fontFamily = fontFamily,
                fontSize = (48f * theme.fontScale).coerceIn(24f, 76f).sp,
                lineHeight = (56f * theme.fontScale).coerceIn(30f, 88f).sp,
                fontWeight = FontWeight.SemiBold,
                color = palette.textColor,
                shadow = palette.textShadow,
                textAlign = textAlign
            ),
            modifier = Modifier.fillMaxWidth()
        )
        Box(
            modifier = Modifier
                .width(96.dp)
                .height(2.dp)
                .background(palette.accentLineColor)
        )
        if (subtitle.isNotBlank()) {
            Text(
                text = subtitle,
                style = TextStyle(
                    fontFamily = fontFamily,
                    fontSize = (22f * theme.fontScale).coerceIn(14f, 36f).sp,
                    color = palette.referenceColor,
                    textAlign = textAlign
                ),
                modifier = Modifier.fillMaxWidth()
            )
        }
    }
}

@Composable
private fun PassageStageView(
    passage: PassageUi,
    highlightedWords: Set<Int>,
    theme: ThemeUiConfig,
    palette: StagePalette,
    translation: String
) {
    val fontFamily = TemplateEngine.resolveFontFamily(theme.fontFamily)
    val textAlign = TemplateEngine.resolveAlignment(theme.alignment)
    val fontSp = TemplateEngine.computeAutoFitFontSp(passage.totalWordCount, theme)
    val lineHeightSp = fontSp * theme.lineHeight
    val hasActiveHighlight = highlightedWords.isNotEmpty()

    val annotatedPassage = buildAnnotatedString {
        var globalWordIdx = 0
        passage.verses.forEachIndexed { vIdx, verse ->
            if (passage.verses.size > 1 || theme.template == TemplateKind.ExpositoryEditorial) {
                withStyle(
                    SpanStyle(
                        color = palette.verseNumberColor,
                        fontSize = (fontSp * 0.52f).sp,
                        fontWeight = FontWeight.Bold,
                        baselineShift = BaselineShift.Superscript
                    )
                ) {
                    append("${verse.verse}\u00A0")
                }
            }

            val words = verse.text.split(Regex("\\s+")).filter { it.isNotBlank() }
            words.forEachIndexed { wIdx, word ->
                val isHighlighted = globalWordIdx in highlightedWords
                val spanStyle = when {
                    isHighlighted && theme.highlightStyle == HighlightKind.WarmGlow -> SpanStyle(
                        color = palette.highlightColor,
                        background = palette.highlightBgColor,
                        fontWeight = FontWeight.Bold,
                        shadow = palette.textShadow
                    )
                    isHighlighted && theme.highlightStyle == HighlightKind.UnderlineAnimated -> SpanStyle(
                        color = palette.highlightColor,
                        fontWeight = FontWeight.SemiBold,
                        textDecoration = TextDecoration.Underline
                    )
                    isHighlighted && theme.highlightStyle == HighlightKind.FocusDim -> SpanStyle(
                        color = palette.textColor,
                        fontWeight = FontWeight.Bold
                    )
                    hasActiveHighlight && theme.highlightStyle == HighlightKind.FocusDim -> SpanStyle(
                        color = palette.dimmedTextColor
                    )
                    else -> SpanStyle(
                        color = palette.textColor,
                        shadow = palette.textShadow
                    )
                }

                withStyle(spanStyle) {
                    append(word)
                }
                if (wIdx < words.lastIndex) {
                    append(" ")
                }
                globalWordIdx++
            }

            if (vIdx < passage.verses.lastIndex) {
                append("  ")
            }
        }
    }

    Column(
        modifier = Modifier.fillMaxWidth(),
        horizontalAlignment = when (theme.alignment) {
            AlignmentKind.Left -> Alignment.Start
            AlignmentKind.Center -> Alignment.CenterHorizontally
            AlignmentKind.Right -> Alignment.End
        },
        verticalArrangement = Arrangement.spacedBy(24.dp)
    ) {
        Text(
            text = annotatedPassage,
            style = TextStyle(
                fontFamily = fontFamily,
                fontSize = fontSp.sp,
                lineHeight = lineHeightSp.sp,
                textAlign = textAlign
            ),
            modifier = Modifier.fillMaxWidth()
        )

        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Box(
                modifier = Modifier
                    .width(42.dp)
                    .height(2.dp)
                    .background(palette.accentLineColor)
            )
            Text(
                text = "${passage.referenceLabel}  ·  $translation",
                style = TextStyle(
                    fontFamily = fontFamily,
                    fontSize = (18f * theme.fontScale).coerceIn(13f, 28f).sp,
                    fontWeight = FontWeight.Medium,
                    letterSpacing = 1.2.sp,
                    color = palette.referenceColor
                )
            )
        }
    }
}
