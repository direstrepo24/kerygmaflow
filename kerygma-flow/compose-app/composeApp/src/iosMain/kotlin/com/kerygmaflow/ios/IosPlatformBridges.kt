package com.kerygmaflow.ios

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.State
import androidx.compose.ui.window.ComposeUIViewController
import com.kerygmaflow.features.assistant.AssistantScreen
import com.kerygmaflow.features.stage.AudienceStage
import com.kerygmaflow.model.StageState
import com.kerygmaflow.model.TemplateKind
import com.kerygmaflow.model.ThemeUiConfig
import platform.UIKit.UIViewController

/**
 * Entry points exported to Swift (`iosApp`) for dual-screen AirPlay / External Display.
 * - Main iPad/iPhone screen hosts `AssistantViewController`
 * - External AirPlay / HDMI `UIWindowScene` hosts `StageViewController` (NO mirroring)
 */
fun StageViewController(stageState: State<StageState>): UIViewController =
    ComposeUIViewController {
        AudienceStage(state = stageState.value)
    }

fun AssistantViewController(
    stageState: State<StageState>,
    onToggleListening: () -> Unit,
    onSimulateVoice: (String) -> Unit,
    onSelectScene: (Int) -> Unit,
    onToggleFreeze: () -> Unit,
    onUndo: () -> Unit,
    onClearOverlay: () -> Unit,
    onSelectTemplate: (TemplateKind) -> Unit,
    onUpdateTheme: (ThemeUiConfig) -> Unit,
    onSavePreset: (String) -> Unit,
    onToggleStageServer: () -> Unit,
    onManualProjectQuery: (String) -> Unit,
    onSearchQueryChange: (String) -> Unit,
    onSelectSuggestion: (com.kerygmaflow.model.VerseSuggestionUi) -> Unit,
    onToggleRequireIntent: (Boolean) -> Unit,
    onImportDocument: () -> Unit,
    onSwitchBibleVersion: (String) -> Unit,
    onToggleLlmRouter: () -> Unit = {}
): UIViewController = ComposeUIViewController {
    MaterialTheme(colorScheme = darkColorScheme()) {
        AssistantScreen(
            state = stageState.value,
            onToggleListening = onToggleListening,
            onSimulateVoice = onSimulateVoice,
            onSelectScene = onSelectScene,
            onToggleFreeze = onToggleFreeze,
            onUndo = onUndo,
            onClearOverlay = onClearOverlay,
            onSelectTemplate = onSelectTemplate,
            onUpdateTheme = onUpdateTheme,
            onSavePreset = onSavePreset,
            onToggleStageServer = onToggleStageServer,
            onManualProjectQuery = onManualProjectQuery,
            onSearchQueryChange = onSearchQueryChange,
            onSelectSuggestion = onSelectSuggestion,
            onToggleRequireIntent = onToggleRequireIntent,
            onImportDocument = onImportDocument,
            onSwitchBibleVersion = onSwitchBibleVersion,
            onToggleLlmRouter = onToggleLlmRouter
        )
    }
}
