package com.kerygmaflow.bridge

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.kerygmaflow.model.*
import uniffi.kf_ffi.*
import java.io.File

/**
 * Thin bridge connecting Compose Multiplatform Desktop to the Rust Zero-Copy Core via UniFFI.
 */
class RustSessionBridge(kfbPath: String) {
    private val session: KerygmaSession = KerygmaSession.newDemo(kfbPath, 0uL)
    private var logicalClockMs: Long = 1_000L

    var state by mutableStateOf(loadInitialState())
        private set

    private fun loadInitialState(): StageState {
        val scenes = session.getScenes().map {
            SceneSummaryUi(
                index = it.index.toInt(),
                title = it.title,
                mediaKind = it.mediaKind,
                subtitle = it.subtitle,
                imagePath = it.imagePath
            )
        }
        val presets = runCatching {
            session.listThemePresets().map { ThemePresetUi(it.name, it.theme.toUi()) }
        }.getOrDefault(emptyList())

        return StageState(
            translation = session.translation(),
            availableVersions = session.listBibleVersions(),
            sermonScopeSize = session.sermonScopeSize().toInt(),
            verseCount = session.verseCount().toInt(),
            currentSceneIndex = 0,
            scenes = scenes,
            theme = session.getCurrentTheme().toUi(),
            presets = presets,
            requireIntent = session.isRequireIntent()
        )
    }

    fun switchBibleVersion(version: String) {
        runCatching { session.switchBibleVersion(version) }.onSuccess { newTranslation ->
            val refreshedPassage = state.activePassage?.let { p ->
                val verses = session.getPassageVerses(p.startId.toUInt(), p.endId.toUInt()).map {
                    VerseUi(
                        id = it.id.toInt(),
                        bookName = it.bookName,
                        chapter = it.chapter.toInt(),
                        verse = it.verse.toInt(),
                        text = it.text
                    )
                }
                p.copy(verses = verses)
            }
            state = state.copy(
                translation = newTranslation,
                verseCount = session.verseCount().toInt(),
                sermonScopeSize = session.sermonScopeSize().toInt(),
                activePassage = refreshedPassage
            )
        }
    }

    fun manualProjectQuery(query: String): Boolean {
        logicalClockMs += 50L
        val trace = runCatching { session.manualProjectQuery(query, logicalClockMs.toULong()) }.getOrNull()
        if (trace != null) {
            state = state.copy(searchSuggestions = emptyList())
            applyTrace(trace)
            return true
        }
        return false
    }

    fun updateSearchQuery(query: String) {
        if (query.isBlank()) {
            state = state.copy(searchSuggestions = emptyList())
            return
        }
        val list = runCatching {
            session.suggestVerses(query, 5u).map {
                VerseSuggestionUi(
                    startId = it.startId.toInt(),
                    endId = it.endId.toInt(),
                    referenceLabel = it.referenceLabel,
                    previewText = it.previewText,
                    inSermon = it.inSermon
                )
            }
        }.getOrDefault(emptyList())
        state = state.copy(searchSuggestions = list)
    }

    fun projectSuggestion(suggestion: VerseSuggestionUi) {
        logicalClockMs += 50L
        val trace = runCatching {
            session.projectPassageIds(
                suggestion.startId.toUInt(),
                suggestion.endId.toUInt(),
                logicalClockMs.toULong()
            )
        }.getOrNull()
        state = state.copy(searchSuggestions = emptyList())
        if (trace != null) {
            applyTrace(trace)
        }
    }

    fun toggleRequireIntent(required: Boolean) {
        runCatching { session.setRequireIntent(required) }
        state = state.copy(requireIntent = required)
    }

    fun importSermonDocument(filePath: String) {
        logicalClockMs += 50L
        runCatching {
            val trace = session.importSermonDocument(filePath, logicalClockMs.toULong())
            val scenes = session.getScenes().map {
                SceneSummaryUi(
                    index = it.index.toInt(),
                    title = it.title,
                    mediaKind = it.mediaKind,
                    subtitle = it.subtitle,
                    imagePath = it.imagePath
                )
            }
            trace to scenes
        }.onSuccess { (trace, scenes) ->
            state = state.copy(
                scenes = scenes,
                sermonScopeSize = session.sermonScopeSize().toInt(),
                importStatus = "Guion cargado (${scenes.size} escenas · grafo ${session.sermonScopeSize()} vers.): ${File(filePath).name}"
            )
            applyTrace(trace)
        }.onFailure { err ->
            state = state.copy(importStatus = "Error importando: ${err.message}")
        }
    }

    fun ingestTranscript(text: String) {
        logicalClockMs += 400L
        val trace = session.ingestTranscript(text, 0.95f, logicalClockMs.toULong())
        applyTrace(trace)
    }

    fun selectTemplate(template: TemplateKind) {
        val defaults = defaultThemeForTemplate(template.toFfi()).toUi()
        updateTheme(defaults)
    }

    fun updateTheme(theme: ThemeUiConfig) {
        logicalClockMs += 50L
        val trace = session.updateTheme(theme.toFfi(), logicalClockMs.toULong())
        applyTrace(trace)
    }

    fun toggleFreeze() {
        logicalClockMs += 50L
        val trace = session.setFreeze(!state.frozen, logicalClockMs.toULong())
        applyTrace(trace)
    }

    fun undo() {
        logicalClockMs += 50L
        session.undo(logicalClockMs.toULong())?.let(::applyTrace)
    }

    fun manualJump(sceneIndex: Int) {
        logicalClockMs += 50L
        session.manualJump(sceneIndex.toUInt(), logicalClockMs.toULong())?.let(::applyTrace)
    }

    fun clearOverlay() {
        logicalClockMs += 50L
        val trace = session.clearOverlay(logicalClockMs.toULong())
        applyTrace(trace)
    }

    fun toggleListening() {
        if (state.isListening) {
            stopListening()
        } else {
            runCatching {
                session.startListening(defaultWhisperModelPath())
            }.onSuccess {
                state = state.copy(isListening = true, micError = null)
            }.onFailure { err ->
                state = state.copy(isListening = false, micError = err.message ?: "Error iniciando micrófono")
            }
        }
    }

    fun stopListening() {
        runCatching { session.stopListening() }
        state = state.copy(isListening = false, micLevelRms = 0f)
    }

    fun saveThemePreset(name: String) {
        runCatching {
            session.saveThemePreset(name, state.theme.toFfi())
            session.listThemePresets().map { ThemePresetUi(it.name, it.theme.toUi()) }
        }.onSuccess { updated ->
            state = state.copy(presets = updated)
        }
    }

    fun toggleStageServer(port: Int = 8765) {
        if (state.stageServer != null) {
            stopStageServer()
        } else {
            runCatching {
                session.startStageServer(port.toUShort())
            }.onSuccess { info ->
                state = state.copy(
                    stageServer = StageServerUi(
                        url = info.url,
                        port = info.port.toInt(),
                        qrSize = info.qrSize.toInt(),
                        qrModules = info.qrModules
                    ),
                    stageServerError = null
                )
            }.onFailure { err ->
                state = state.copy(stageServerError = err.message ?: "Error iniciando servidor /stage")
            }
        }
    }

    fun stopStageServer() {
        runCatching { session.stopStageServer() }
        state = state.copy(stageServer = null)
    }

    fun toggleLlmRouter() {
        if (state.llmActive) {
            stopLlmRouter()
        } else {
            state = state.copy(llmStatus = "Iniciando Gemma 3 1B Metal…")
            Thread({
                runCatching {
                    session.startLlmRouter(defaultGemmaModelPath(), 8781u)
                }.onSuccess { modelName ->
                    state = state.copy(llmActive = true, llmStatus = "Gemma activo ($modelName)")
                }.onFailure { err ->
                    state = state.copy(llmActive = false, llmStatus = "Error Gemma: ${err.message}")
                }
            }, "kf-gemma-starter").start()
        }
    }

    fun stopLlmRouter() {
        runCatching { session.stopLlmRouter() }
        state = state.copy(llmActive = false, llmStatus = null)
    }

    fun pollLiveEvents() {
        val snap = runCatching { session.pollLiveEvents() }.getOrNull() ?: return
        for (trace in snap.newTraces) {
            applyTrace(trace)
        }
        if (
            state.isListening != snap.isListening ||
            state.micLevelRms != snap.micLevelRms ||
            state.lastTranscript != snap.lastTranscript
        ) {
            state = state.copy(
                isListening = snap.isListening,
                micLevelRms = snap.micLevelRms,
                lastTranscript = snap.lastTranscript
            )
        }
    }

    private fun applyTrace(trace: FfiDecisionTrace) {
        var next = state
        val deltaDescriptions = mutableListOf<String>()

        for (delta in trace.deltas) {
            when (delta) {
                is FfiStageDelta.JumpToScene -> {
                    val idx = delta.sceneId.toInt()
                    deltaDescriptions += "JumpToScene($idx)"
                    next = next.copy(
                        currentSceneIndex = idx,
                        activePassage = null,
                        highlightedWords = emptySet(),
                        lastHighlightedWord = null
                    )
                }
                is FfiStageDelta.ShowPassage -> {
                    val s = delta.startId
                    val e = delta.endId
                    deltaDescriptions += "ShowPassage($s..=$e)"
                    val verses = session.getPassageVerses(s, e).map {
                        VerseUi(
                            id = it.id.toInt(),
                            bookName = it.bookName,
                            chapter = it.chapter.toInt(),
                            verse = it.verse.toInt(),
                            text = it.text
                        )
                    }
                    next = next.copy(
                        activePassage = PassageUi(s.toInt(), e.toInt(), verses),
                        highlightedWords = emptySet(),
                        lastHighlightedWord = null
                    )
                }
                is FfiStageDelta.HighlightWord -> {
                    val w = delta.wordIndex.toInt()
                    deltaDescriptions += "HighlightWord($w)"
                    next = next.copy(
                        highlightedWords = next.highlightedWords + w,
                        lastHighlightedWord = w
                    )
                }
                is FfiStageDelta.UpdateTheme -> {
                    deltaDescriptions += "UpdateTheme(${delta.theme.templateId})"
                    next = next.copy(theme = delta.theme.toUi())
                }
                FfiStageDelta.ClearOverlay -> {
                    deltaDescriptions += "ClearOverlay"
                    next = next.copy(
                        activePassage = null,
                        highlightedWords = emptySet(),
                        lastHighlightedWord = null
                    )
                }
                is FfiStageDelta.Freeze -> {
                    deltaDescriptions += "Freeze(${delta.frozen})"
                    next = next.copy(frozen = delta.frozen)
                }
            }
        }

        val logItem = TraceLogItem(
            timestampMs = trace.timestampMs.toLong(),
            sceneBefore = trace.sceneBefore.toInt(),
            sceneAfter = trace.sceneAfter.toInt(),
            reason = trace.reason.name,
            deltaSummary = if (deltaDescriptions.isEmpty()) "(sin deltas)" else deltaDescriptions.joinToString(", ")
        )
        state = next.copy(traces = (next.traces + logItem).takeLast(60))
    }

    companion object {
        fun defaultKfbPath(): String {
            val dir = File(System.getProperty("user.home"), ".kerygmaflow/bibles")
            dir.mkdirs()
            val rvr1960 = File(dir, "RVR1960.kfb")
            if (rvr1960.exists()) return rvr1960.absolutePath
            val legacyFull = File(System.getProperty("user.home"), ".kerygmaflow/biblia_es.kfb")
            if (legacyFull.exists()) return legacyFull.absolutePath
            return File(dir, "RVR1960.kfb").absolutePath
        }

        fun defaultWhisperModelPath(): String {
            val dir = File(System.getProperty("user.home"), ".kerygmaflow/models")
            dir.mkdirs()
            return File(dir, "ggml-base.bin").absolutePath
        }

        fun defaultGemmaModelPath(): String {
            val dir = File(System.getProperty("user.home"), ".kerygmaflow/models")
            dir.mkdirs()
            return File(dir, "gemma-3-1b-it-Q4_K_M.gguf").absolutePath
        }
    }
}

private fun FfiThemeConfig.toUi() = ThemeUiConfig(
    template = when (templateId) {
        FfiTemplateId.CINEMATIC_STORY -> TemplateKind.CinematicStory
        FfiTemplateId.EXPOSITORY_EDITORIAL -> TemplateKind.ExpositoryEditorial
        FfiTemplateId.PURE_MINIMAL -> TemplateKind.PureMinimal
        FfiTemplateId.HIGH_CONTRAST_STAGE -> TemplateKind.HighContrastStage
    },
    fontFamily = when (fontFamily) {
        FfiFontFamily.EDITORIAL_SERIF -> FontKind.EditorialSerif
        FfiFontFamily.GEOMETRIC_SANS -> FontKind.GeometricSans
        FfiFontFamily.DISPLAY_SERIF -> FontKind.DisplaySerif
        FfiFontFamily.CLASSIC_SANS -> FontKind.ClassicSans
    },
    fontScale = fontScale,
    lineHeight = lineHeight,
    safeMargin = safeMargin,
    alignment = when (alignment) {
        FfiTextAlignment.LEFT -> AlignmentKind.Left
        FfiTextAlignment.CENTER -> AlignmentKind.Center
        FfiTextAlignment.RIGHT -> AlignmentKind.Right
    },
    highlightStyle = when (highlightStyle) {
        FfiHighlightStyle.UNDERLINE_ANIMATED -> HighlightKind.UnderlineAnimated
        FfiHighlightStyle.WARM_GLOW -> HighlightKind.WarmGlow
        FfiHighlightStyle.FOCUS_DIM -> HighlightKind.FocusDim
    }
)

private fun TemplateKind.toFfi() = when (this) {
    TemplateKind.CinematicStory -> FfiTemplateId.CINEMATIC_STORY
    TemplateKind.ExpositoryEditorial -> FfiTemplateId.EXPOSITORY_EDITORIAL
    TemplateKind.PureMinimal -> FfiTemplateId.PURE_MINIMAL
    TemplateKind.HighContrastStage -> FfiTemplateId.HIGH_CONTRAST_STAGE
}

private fun ThemeUiConfig.toFfi() = FfiThemeConfig(
    templateId = template.toFfi(),
    fontFamily = when (fontFamily) {
        FontKind.EditorialSerif -> FfiFontFamily.EDITORIAL_SERIF
        FontKind.GeometricSans -> FfiFontFamily.GEOMETRIC_SANS
        FontKind.DisplaySerif -> FfiFontFamily.DISPLAY_SERIF
        FontKind.ClassicSans -> FfiFontFamily.CLASSIC_SANS
    },
    fontScale = fontScale,
    lineHeight = lineHeight,
    safeMargin = safeMargin,
    alignment = when (alignment) {
        AlignmentKind.Left -> FfiTextAlignment.LEFT
        AlignmentKind.Center -> FfiTextAlignment.CENTER
        AlignmentKind.Right -> FfiTextAlignment.RIGHT
    },
    highlightStyle = when (highlightStyle) {
        HighlightKind.UnderlineAnimated -> FfiHighlightStyle.UNDERLINE_ANIMATED
        HighlightKind.WarmGlow -> FfiHighlightStyle.WARM_GLOW
        HighlightKind.FocusDim -> FfiHighlightStyle.FOCUS_DIM
    }
)
