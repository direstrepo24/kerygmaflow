package com.kerygmaflow

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.toComposeImageBitmap
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.WindowPosition
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import com.kerygmaflow.bridge.RustSessionBridge
import com.kerygmaflow.features.assistant.AssistantScreen
import com.kerygmaflow.features.stage.AudienceStage
import kotlinx.coroutines.delay
import java.awt.FileDialog
import java.awt.Frame
import java.io.File

fun main() = application {
    val bridge = remember { RustSessionBridge(RustSessionBridge.defaultKfbPath()) }

    LaunchedEffect(Unit) {
        while (true) {
            bridge.pollLiveEvents()
            delay(33L)
        }
    }

    DisposableEffect(Unit) {
        onDispose {
            bridge.stopListening()
            bridge.stopStageServer()
            bridge.stopLlmRouter()
        }
    }

    // Window 1: Preacher Console (AssistantScreen)
    Window(
        onCloseRequest = {
            bridge.stopListening()
            bridge.stopStageServer()
            bridge.stopLlmRouter()
            exitApplication()
        },
        title = "KerygmaFlow — Consola del Predicador",
        state = rememberWindowState(
            width = 960.dp,
            height = 720.dp,
            position = WindowPosition(40.dp, 60.dp)
        )
    ) {
        MaterialTheme(colorScheme = darkColorScheme()) {
            AssistantScreen(
                state = bridge.state,
                onToggleListening = bridge::toggleListening,
                onSimulateVoice = bridge::ingestTranscript,
                onSelectScene = bridge::manualJump,
                onToggleFreeze = bridge::toggleFreeze,
                onUndo = bridge::undo,
                onClearOverlay = bridge::clearOverlay,
                onSelectTemplate = bridge::selectTemplate,
                onUpdateTheme = bridge::updateTheme,
                onSavePreset = bridge::saveThemePreset,
                onToggleStageServer = { bridge.toggleStageServer() },
                onManualProjectQuery = { bridge.manualProjectQuery(it) },
                onSearchQueryChange = bridge::updateSearchQuery,
                onSelectSuggestion = bridge::projectSuggestion,
                onToggleRequireIntent = bridge::toggleRequireIntent,
                onImportDocument = {
                    val dialog = FileDialog(null as Frame?, "Importar Guion (.pptx, .docx, .md, .txt)", FileDialog.LOAD)
                    dialog.isVisible = true
                    if (dialog.directory != null && dialog.file != null) {
                        bridge.importSermonDocument(File(dialog.directory, dialog.file).absolutePath)
                    }
                },
                onSwitchBibleVersion = bridge::switchBibleVersion,
                onToggleLlmRouter = bridge::toggleLlmRouter
            )
        }
    }

    // Window 2: Clean 16:9 Audience Stage (ready for Zoom/OBS/External Display)
    Window(
        onCloseRequest = ::exitApplication,
        title = "KerygmaFlow — Audience Stage (16:9)",
        state = rememberWindowState(
            width = 1120.dp,
            height = 630.dp,
            position = WindowPosition(160.dp, 120.dp)
        )
    ) {
        AudienceStage(
            state = bridge.state,
            imageLoader = { path ->
                runCatching {
                    val bytes = File(path).readBytes()
                    org.jetbrains.skia.Image.makeFromEncoded(bytes).toComposeImageBitmap()
                }.getOrNull()
            }
        )
    }
}
