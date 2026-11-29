package com.kerygmaflow.model

enum class TemplateKind(val label: String, val tagline: String) {
    CinematicStory("Storytelling Cinemático", "Fondo oscuro, viñeta suave, Serif y brillo ámbar"),
    ExpositoryEditorial("Estudio Expositivo", "Papel crema editorial para porciones largas"),
    PureMinimal("Minimalista Puro", "Negro/blanco puro, cero distracciones"),
    HighContrastStage("Alto Contraste", "Máxima legibilidad para auditorios iluminados")
}

enum class FontKind(val label: String) {
    EditorialSerif("Serif Editorial"),
    GeometricSans("Sans Geométrica"),
    DisplaySerif("Display Serif"),
    ClassicSans("Sans Clásica")
}

enum class AlignmentKind(val label: String) {
    Left("Izquierda"),
    Center("Centro"),
    Right("Derecha")
}

enum class HighlightKind(val label: String) {
    UnderlineAnimated("Subrayado"),
    WarmGlow("Brillo Cálido"),
    FocusDim("Focus Dim")
}

data class ThemeUiConfig(
    val template: TemplateKind = TemplateKind.CinematicStory,
    val fontFamily: FontKind = FontKind.EditorialSerif,
    val fontScale: Float = 1.05f,
    val lineHeight: Float = 1.45f,
    val safeMargin: Float = 0.07f,
    val alignment: AlignmentKind = AlignmentKind.Center,
    val highlightStyle: HighlightKind = HighlightKind.WarmGlow
)

data class VerseUi(
    val id: Int,
    val bookName: String,
    val chapter: Int,
    val verse: Int,
    val text: String
)

data class PassageUi(
    val startId: Int,
    val endId: Int,
    val verses: List<VerseUi>
) {
    val referenceLabel: String
        get() {
            val first = verses.firstOrNull() ?: return ""
            val last = verses.lastOrNull() ?: first
            return if (first.verse == last.verse) {
                "${first.bookName} ${first.chapter}:${first.verse}"
            } else {
                "${first.bookName} ${first.chapter}:${first.verse}–${last.verse}"
            }
        }

    val totalWordCount: Int
        get() = verses.sumOf { it.text.split(Regex("\\s+")).count { w -> w.isNotBlank() } }
}

data class SceneSummaryUi(
    val index: Int,
    val title: String,
    val mediaKind: String,
    val subtitle: String,
    val imagePath: String? = null
)

data class TraceLogItem(
    val timestampMs: Long,
    val sceneBefore: Int,
    val sceneAfter: Int,
    val reason: String,
    val deltaSummary: String
)

data class ThemePresetUi(
    val name: String,
    val theme: ThemeUiConfig
)

data class StageServerUi(
    val url: String,
    val port: Int,
    val qrSize: Int,
    val qrModules: List<Boolean>
)

data class VerseSuggestionUi(
    val startId: Int,
    val endId: Int,
    val referenceLabel: String,
    val previewText: String,
    val inSermon: Boolean
)

data class StageState(
    val translation: String = "RVR1960",
    val availableVersions: List<String> = listOf("RVR1960"),
    val sermonScopeSize: Int = 0,
    val verseCount: Int = 0,
    val searchSuggestions: List<VerseSuggestionUi> = emptyList(),
    val currentSceneIndex: Int = 0,
    val scenes: List<SceneSummaryUi> = emptyList(),
    val activePassage: PassageUi? = null,
    val highlightedWords: Set<Int> = emptySet(),
    val lastHighlightedWord: Int? = null,
    val theme: ThemeUiConfig = ThemeUiConfig(),
    val presets: List<ThemePresetUi> = emptyList(),
    val stageServer: StageServerUi? = null,
    val stageServerError: String? = null,
    val frozen: Boolean = false,
    val requireIntent: Boolean = true,
    val llmActive: Boolean = false,
    val llmStatus: String? = null,
    val importStatus: String? = null,
    val isListening: Boolean = false,
    val micLevelRms: Float = 0f,
    val lastTranscript: String? = null,
    val micError: String? = null,
    val traces: List<TraceLogItem> = emptyList()
)
