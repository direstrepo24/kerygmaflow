package com.kerygmaflow.features.assistant

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.kerygmaflow.features.output.OutputControlPanel
import com.kerygmaflow.features.theming.ThemeControlPanel
import com.kerygmaflow.model.*

@Composable
fun AssistantScreen(
    state: StageState,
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
    onSelectSuggestion: (VerseSuggestionUi) -> Unit,
    onToggleRequireIntent: (Boolean) -> Unit,
    onImportDocument: () -> Unit,
    onSwitchBibleVersion: (String) -> Unit,
    onToggleLlmRouter: () -> Unit,
    modifier: Modifier = Modifier
) {
    var transcriptInput by remember { mutableStateOf("") }
    var manualQueryInput by remember { mutableStateOf("") }
    var versionMenuExpanded by remember { mutableStateOf(false) }
    var activeTab by remember { mutableStateOf(0) }

    val quickUtterances = remember {
        listOf(
            "Cita Escena 1 (Ef 1:22-23)" to "abramos en Efesios uno del veintidós al veintitrés",
            "Leer + Resaltar Ef 1:22" to "y sometió todas las cosas bajo sus pies y lo dio por cabeza a la iglesia",
            "Intento Spoiler Escena 3" to "porque de tal manera amó Dios al mundo",
            "Avanzar Escena 2 (Sal 23:1-4)" to "recordemos que el señor es nuestro pastor",
            "Cita Espontánea (1 Jn 3:7)" to "vamos a primera de Juan tres siete",
            "Salmo 23:1 (Lectura continua)" to "miren Salmo veintitrés uno",
            "Continuar Salmo 23:2 (idx+1)" to "en lugares de delicados pastos me hará descansar junto a aguas de reposo"
        )
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .background(Color(0xFF12151C))
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        // Header + Safety Controls
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween
        ) {
            Column {
                Text(
                    "KerygmaFlow — Consola del Predicador",
                    style = MaterialTheme.typography.titleMedium,
                    color = Color.White,
                    fontWeight = FontWeight.SemiBold
                )
                Text(
                    "Core Rust Zero-Copy · ${state.translation} (${state.verseCount} vers.) · Grafo guion: ${state.sermonScopeSize} vers.",
                    style = MaterialTheme.typography.bodySmall,
                    color = Color(0xFF9AA4B2)
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Box {
                    OutlinedButton(onClick = { versionMenuExpanded = true }) {
                        Text("📖 ${state.translation} ▾")
                    }
                    DropdownMenu(
                        expanded = versionMenuExpanded,
                        onDismissRequest = { versionMenuExpanded = false }
                    ) {
                        state.availableVersions.forEach { ver ->
                            DropdownMenuItem(
                                text = { Text(ver) },
                                onClick = {
                                    versionMenuExpanded = false
                                    onSwitchBibleVersion(ver)
                                }
                            )
                        }
                    }
                }
                Button(
                    onClick = onToggleLlmRouter,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = if (state.llmActive) Color(0xFF7C3AED) else Color(0xFF2B3240)
                    )
                ) {
                    Text(if (state.llmActive) "🧠 Gemma ON" else "🧠 Gemma 1B")
                }
                Button(
                    onClick = onToggleListening,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = if (state.isListening) Color(0xFFDC2626) else Color(0xFF16A34A)
                    )
                ) {
                    Text(if (state.isListening) "⏹ Detener Mic" else "🎙 Escuchar")
                }
                Button(
                    onClick = onToggleFreeze,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = if (state.frozen) Color(0xFFD97706) else Color(0xFF2B3240)
                    )
                ) {
                    Text(if (state.frozen) "CONGELADO" else "Congelar")
                }
                OutlinedButton(onClick = onUndo) { Text("Deshacer") }
                OutlinedButton(onClick = onClearOverlay) { Text("Limpiar") }
            }
        }

        // Live Microphone Status + VU Meter + Last Recognized Spanish Transcript
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(8.dp),
            color = Color(0xFF191E28)
        ) {
            Column(Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    Text(
                        text = if (state.isListening) "● ESCUCHANDO (Offline Metal STT)" else "○ Micrófono en pausa",
                        color = if (state.isListening) Color(0xFF4ADE80) else Color(0xFF9AA4B2),
                        style = MaterialTheme.typography.labelMedium,
                        fontWeight = FontWeight.SemiBold
                    )
                    if (state.llmStatus != null) {
                        Text(
                            text = if (state.llmActive) "● ${state.llmStatus}" else "◌ ${state.llmStatus}",
                            color = if (state.llmActive) Color(0xFFC084FC) else Color(0xFFF5B942),
                            style = MaterialTheme.typography.labelSmall,
                            fontWeight = FontWeight.SemiBold
                        )
                    }
                    LinearProgressIndicator(
                        progress = { (state.micLevelRms * 10f).coerceIn(0f, 1f) },
                        modifier = Modifier.weight(1f).height(6.dp),
                        color = Color(0xFFF5B942),
                        trackColor = Color(0xFF2A3140)
                    )
                }
                if (state.micError != null) {
                    Text(
                        text = "⚠ ${state.micError}",
                        color = Color(0xFFF87171),
                        style = MaterialTheme.typography.bodySmall
                    )
                } else {
                    val lastReason = state.traces.lastOrNull()?.let { " → [${it.reason}]" } ?: ""
                    Text(
                        text = state.lastTranscript?.let { "Última voz reconocida: \"$it\"$lastReason" }
                            ?: "Pulsa '🎙 Escuchar' y di por ejemplo: \"Efesios uno del veintidós al veintitrés\"",
                        color = Color(0xFFD5DCE6),
                        style = MaterialTheme.typography.bodySmall
                    )
                }
            }
        }

        // Tabs: Simulador & Escenas | Theming | Salida & QR | Bitácora ODD
        TabRow(selectedTabIndex = activeTab) {
            Tab(selected = activeTab == 0, onClick = { activeTab = 0 }, text = { Text("Voz & Escenas") })
            Tab(selected = activeTab == 1, onClick = { activeTab = 1 }, text = { Text("Theming") })
            Tab(
                selected = activeTab == 2,
                onClick = { activeTab = 2 },
                text = { Text(if (state.stageServer != null) "Salida & QR ●" else "Salida & QR") }
            )
            Tab(selected = activeTab == 3, onClick = { activeTab = 3 }, text = { Text("ODD (${state.traces.size})") })
        }

        when (activeTab) {
            0 -> {
                Column(
                    modifier = Modifier.fillMaxSize(),
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    // Quick Manual Scripture Projection + Document Import + Intent Guard Switch
                    Surface(
                        modifier = Modifier.fillMaxWidth(),
                        shape = RoundedCornerShape(10.dp),
                        tonalElevation = 2.dp
                    ) {
                        Column(Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp)
                            ) {
                                OutlinedTextField(
                                    value = manualQueryInput,
                                    onValueChange = {
                                        manualQueryInput = it
                                        onSearchQueryChange(it)
                                    },
                                    placeholder = { Text("Buscar cita o palabra (primero tu PPT, luego RVR1960)") },
                                    singleLine = true,
                                    trailingIcon = if (manualQueryInput.isNotEmpty()) {
                                        {
                                            TextButton(
                                                onClick = {
                                                    manualQueryInput = ""
                                                    onSearchQueryChange("")
                                                }
                                            ) {
                                                Text("✕")
                                            }
                                        }
                                    } else {
                                        null
                                    },
                                    modifier = Modifier.weight(1f)
                                )
                                Button(
                                    onClick = {
                                        if (manualQueryInput.isNotBlank()) {
                                            val top = state.searchSuggestions.firstOrNull()
                                            if (top != null) {
                                                onSelectSuggestion(top)
                                                manualQueryInput = top.referenceLabel
                                            } else {
                                                onManualProjectQuery(manualQueryInput)
                                            }
                                            onSearchQueryChange("")
                                        }
                                    }
                                ) {
                                    Text("Proyectar")
                                }
                                OutlinedButton(onClick = onImportDocument) {
                                    Text("📂 PPTX / DOCX / MD")
                                }
                            }
                            if (state.searchSuggestions.isNotEmpty()) {
                                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                    state.searchSuggestions.forEach { sug ->
                                        Row(
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .clip(RoundedCornerShape(6.dp))
                                                .background(if (sug.inSermon) Color(0xFF1B3328) else Color(0xFF1D2330))
                                                .clickable {
                                                    onSelectSuggestion(sug)
                                                    manualQueryInput = sug.referenceLabel
                                                    onSearchQueryChange("")
                                                }
                                                .padding(horizontal = 10.dp, vertical = 6.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(8.dp)
                                        ) {
                                            Text(
                                                text = if (sug.inSermon) "PPT" else state.translation,
                                                color = if (sug.inSermon) Color(0xFF4ADE80) else Color(0xFFF5B942),
                                                style = MaterialTheme.typography.labelSmall,
                                                fontWeight = FontWeight.Bold
                                            )
                                            Text(
                                                text = sug.referenceLabel,
                                                color = Color.White,
                                                style = MaterialTheme.typography.labelLarge,
                                                fontWeight = FontWeight.SemiBold
                                            )
                                            Text(
                                                text = sug.previewText,
                                                color = Color(0xFFB0BAC9),
                                                style = MaterialTheme.typography.bodySmall,
                                                maxLines = 1
                                            )
                                        }
                                    }
                                }
                            }
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween
                            ) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Switch(
                                        checked = state.requireIntent,
                                        onCheckedChange = onToggleRequireIntent
                                    )
                                    Text(
                                        "Guardia de intención: activar búsqueda por idea solo tras \"en la escritura\" / \"vamos a ver\"",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = Color(0xFFB0BAC9)
                                    )
                                }
                                if (state.importStatus != null) {
                                    Text(
                                        state.importStatus,
                                        style = MaterialTheme.typography.labelSmall,
                                        color = Color(0xFF4ADE80)
                                    )
                                }
                            }
                        }
                    }

                    Row(
                        modifier = Modifier.weight(1f).fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(12.dp)
                    ) {
                    // Left: Scenes
                    Surface(
                        modifier = Modifier.weight(0.45f).fillMaxHeight(),
                        shape = RoundedCornerShape(10.dp),
                        tonalElevation = 2.dp
                    ) {
                        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text("Guion de Escenas (N → N+1)", style = MaterialTheme.typography.titleSmall)
                            LazyColumn(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                items(state.scenes) { scene ->
                                    val isCurrent = scene.index == state.currentSceneIndex
                                    Row(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .clip(RoundedCornerShape(8.dp))
                                            .background(if (isCurrent) Color(0xFF283A5A) else Color(0xFF1C212B))
                                            .clickable { onSelectScene(scene.index) }
                                            .padding(10.dp),
                                        verticalAlignment = Alignment.CenterVertically
                                    ) {
                                        Text(
                                            "#${scene.index}",
                                            color = if (isCurrent) Color(0xFFF5B942) else Color(0xFF8B95A5),
                                            fontWeight = FontWeight.Bold,
                                            modifier = Modifier.width(30.dp)
                                        )
                                        Column {
                                            Text(scene.title, color = Color.White, style = MaterialTheme.typography.bodyMedium)
                                            Text(scene.subtitle, color = Color(0xFF9AA4B2), style = MaterialTheme.typography.bodySmall)
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Right: Voice Simulator
                    Surface(
                        modifier = Modifier.weight(0.55f).fillMaxHeight(),
                        shape = RoundedCornerShape(10.dp),
                        tonalElevation = 2.dp
                    ) {
                        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text("Simulador de Voz (STT en Español)", style = MaterialTheme.typography.titleSmall)
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                OutlinedTextField(
                                    value = transcriptInput,
                                    onValueChange = { transcriptInput = it },
                                    placeholder = { Text("Ej: Efesios uno del veintidós al veintitrés") },
                                    singleLine = true,
                                    modifier = Modifier.weight(1f)
                                )
                                Button(
                                    onClick = {
                                        if (transcriptInput.isNotBlank()) {
                                            onSimulateVoice(transcriptInput)
                                            transcriptInput = ""
                                        }
                                    }
                                ) {
                                    Text("Enviar")
                                }
                            }

                            Text("Disparadores Rápidos (Escenarios ODD)", style = MaterialTheme.typography.labelMedium)
                            LazyColumn(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                items(quickUtterances) { (label, phrase) ->
                                    OutlinedButton(
                                        onClick = { onSimulateVoice(phrase) },
                                        modifier = Modifier.fillMaxWidth()
                                    ) {
                                        Column(Modifier.fillMaxWidth()) {
                                            Text(label, fontWeight = FontWeight.SemiBold)
                                            Text("\"$phrase\"", style = MaterialTheme.typography.bodySmall)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                }
            }

            1 -> {
                Surface(
                    modifier = Modifier.fillMaxSize(),
                    shape = RoundedCornerShape(10.dp),
                    tonalElevation = 2.dp
                ) {
                    ThemeControlPanel(
                        theme = state.theme,
                        presets = state.presets,
                        onSelectTemplate = onSelectTemplate,
                        onUpdateTheme = onUpdateTheme,
                        onSavePreset = onSavePreset
                    )
                }
            }

            2 -> {
                Surface(
                    modifier = Modifier.fillMaxSize(),
                    shape = RoundedCornerShape(10.dp),
                    tonalElevation = 2.dp
                ) {
                    OutputControlPanel(
                        server = state.stageServer,
                        serverError = state.stageServerError,
                        onToggleServer = onToggleStageServer
                    )
                }
            }

            3 -> {
                Surface(
                    modifier = Modifier.fillMaxSize(),
                    shape = RoundedCornerShape(10.dp),
                    tonalElevation = 2.dp
                ) {
                    LazyColumn(
                        modifier = Modifier.fillMaxSize().padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp)
                    ) {
                        items(state.traces.reversed()) { trace ->
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(6.dp))
                                    .background(Color(0xFF1A1F29))
                                    .padding(8.dp),
                                horizontalArrangement = Arrangement.SpaceBetween
                            ) {
                                Column {
                                    Text(
                                        "[${trace.reason}] Escena ${trace.sceneBefore} → ${trace.sceneAfter}",
                                        color = Color(0xFFF5B942),
                                        style = MaterialTheme.typography.labelLarge
                                    )
                                    Text(
                                        trace.deltaSummary,
                                        color = Color(0xFFD0D7E2),
                                        style = MaterialTheme.typography.bodySmall
                                    )
                                }
                                Text(
                                    "${trace.timestampMs}ms",
                                    color = Color(0xFF7D8796),
                                    style = MaterialTheme.typography.bodySmall
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}
