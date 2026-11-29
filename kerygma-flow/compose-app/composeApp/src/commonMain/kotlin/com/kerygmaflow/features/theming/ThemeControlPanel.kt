package com.kerygmaflow.features.theming

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.kerygmaflow.model.*

@Composable
fun ThemeControlPanel(
    theme: ThemeUiConfig,
    presets: List<ThemePresetUi>,
    onSelectTemplate: (TemplateKind) -> Unit,
    onUpdateTheme: (ThemeUiConfig) -> Unit,
    onSavePreset: (String) -> Unit,
    modifier: Modifier = Modifier
) {
    var presetName by remember { mutableStateOf("") }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Text("Presets Guardados (redb)", style = MaterialTheme.typography.titleSmall)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(
                value = presetName,
                onValueChange = { presetName = it },
                placeholder = { Text("Ej: Culto Domingo Noche") },
                singleLine = true,
                modifier = Modifier.weight(1f)
            )
            Button(
                onClick = {
                    val trimmed = presetName.trim()
                    if (trimmed.isNotEmpty()) {
                        onSavePreset(trimmed)
                        presetName = ""
                    }
                }
            ) {
                Text("Guardar")
            }
        }
        if (presets.isNotEmpty()) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                presets.forEach { preset ->
                    AssistChip(
                        onClick = { onUpdateTheme(preset.theme) },
                        label = { Text(preset.name) }
                    )
                }
            }
        }

        HorizontalDivider()

        Text("Plantillas Base (en vivo)", style = MaterialTheme.typography.titleSmall)
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            TemplateKind.entries.forEach { tpl ->
                val selected = theme.template == tpl
                FilterChip(
                    selected = selected,
                    onClick = { onSelectTemplate(tpl) },
                    label = {
                        Column(Modifier.padding(vertical = 4.dp)) {
                            Text(tpl.label, style = MaterialTheme.typography.labelLarge)
                            Text(tpl.tagline, style = MaterialTheme.typography.bodySmall)
                        }
                    },
                    modifier = Modifier.fillMaxWidth()
                )
            }
        }

        HorizontalDivider()

        Text("Tipografía", style = MaterialTheme.typography.titleSmall)
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp)
        ) {
            FontKind.entries.forEach { f ->
                FilterChip(
                    selected = theme.fontFamily == f,
                    onClick = { onUpdateTheme(theme.copy(fontFamily = f)) },
                    label = { Text(f.label, maxLines = 1) },
                    modifier = Modifier.weight(1f)
                )
            }
        }

        Text("Escala base: ${(theme.fontScale * 100).toInt()}%", style = MaterialTheme.typography.labelMedium)
        Slider(
            value = theme.fontScale,
            onValueChange = { onUpdateTheme(theme.copy(fontScale = it)) },
            valueRange = 0.65f..1.80f
        )

        Text("Interlineado: ${String.format("%.2f", theme.lineHeight)}x", style = MaterialTheme.typography.labelMedium)
        Slider(
            value = theme.lineHeight,
            onValueChange = { onUpdateTheme(theme.copy(lineHeight = it)) },
            valueRange = 1.10f..2.00f
        )

        Text("Margen seguro (overscan): ${(theme.safeMargin * 100).toInt()}%", style = MaterialTheme.typography.labelMedium)
        Slider(
            value = theme.safeMargin,
            onValueChange = { onUpdateTheme(theme.copy(safeMargin = it)) },
            valueRange = 0.03f..0.16f
        )

        HorizontalDivider()

        Text("Alineación", style = MaterialTheme.typography.titleSmall)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            AlignmentKind.entries.forEach { align ->
                FilterChip(
                    selected = theme.alignment == align,
                    onClick = { onUpdateTheme(theme.copy(alignment = align)) },
                    label = { Text(align.label) }
                )
            }
        }

        Text("Estilo de Resaltado", style = MaterialTheme.typography.titleSmall)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            HighlightKind.entries.forEach { hl ->
                FilterChip(
                    selected = theme.highlightStyle == hl,
                    onClick = { onUpdateTheme(theme.copy(highlightStyle = hl)) },
                    label = { Text(hl.label) }
                )
            }
        }
    }
}
