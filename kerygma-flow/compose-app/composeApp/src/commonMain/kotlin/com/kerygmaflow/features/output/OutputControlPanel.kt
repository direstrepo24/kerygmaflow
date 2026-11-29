package com.kerygmaflow.features.output

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.kerygmaflow.model.StageServerUi

@Composable
fun OutputControlPanel(
    server: StageServerUi?,
    serverError: String?,
    onToggleServer: () -> Unit,
    modifier: Modifier = Modifier
) {
    Column(
        modifier = modifier
            .fillMaxSize()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp)
    ) {
        Text(
            "Proyección Inalámbrica Universal (Wi-Fi / Navegador)",
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold
        )
        Text(
            "Sirve /stage en tu red local vía WebSocket (< 15 ms, 100% offline). " +
                "Abre la URL o escanea el código QR desde cualquier TV, proyector, iPad o navegador conectado al mismo Wi-Fi.",
            style = MaterialTheme.typography.bodySmall,
            color = Color(0xFFB0BAC9)
        )

        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Button(
                onClick = onToggleServer,
                colors = ButtonDefaults.buttonColors(
                    containerColor = if (server != null) Color(0xFFDC2626) else Color(0xFF2563EB)
                )
            ) {
                Text(if (server != null) "Detener Servidor /stage" else "Iniciar Proyección Wi-Fi")
            }
            if (server != null) {
                Text(
                    "● ACTIVO EN PUERTO ${server.port}",
                    color = Color(0xFF4ADE80),
                    style = MaterialTheme.typography.labelMedium,
                    fontWeight = FontWeight.Bold
                )
            }
        }

        if (serverError != null) {
            Text(
                "⚠ $serverError",
                color = Color(0xFFF87171),
                style = MaterialTheme.typography.bodySmall
            )
        }

        if (server != null) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(12.dp))
                    .background(Color(0xFF1A202B))
                    .padding(16.dp),
                horizontalArrangement = Arrangement.spacedBy(20.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                // Crisp vector QR rendered directly from Rust `qrcode` matrix
                Box(
                    modifier = Modifier
                        .size(200.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .background(Color.White)
                        .padding(12.dp)
                ) {
                    QrCodeCanvas(
                        size = server.qrSize,
                        modules = server.qrModules,
                        modifier = Modifier.fillMaxSize()
                    )
                }

                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        "URL de Proyección (/stage)",
                        style = MaterialTheme.typography.labelMedium,
                        color = Color(0xFF9AA4B2)
                    )
                    SelectionContainerBox(server.url)
                    Text(
                        "Respeta en tiempo real el Template activo, fuentes, márgenes seguros y resaltado palabra por palabra.",
                        style = MaterialTheme.typography.bodySmall,
                        color = Color(0xFFCBD5E1)
                    )
                }
            }
        }
    }
}

@Composable
private fun SelectionContainerBox(url: String) {
    androidx.compose.foundation.text.selection.SelectionContainer {
        Text(
            text = url,
            style = MaterialTheme.typography.titleMedium,
            color = Color(0xFFF5B942),
            fontWeight = FontWeight.Bold
        )
    }
}

@Composable
private fun QrCodeCanvas(
    size: Int,
    modules: List<Boolean>,
    modifier: Modifier = Modifier
) {
    Canvas(modifier = modifier) {
        if (size <= 0 || modules.size < size * size) return@Canvas
        val cell = minOf(this.size.width, this.size.height) / size.toFloat()
        for (y in 0 until size) {
            for (x in 0 until size) {
                if (modules[y * size + x]) {
                    drawRect(
                        color = Color.Black,
                        topLeft = Offset(x * cell, y * cell),
                        size = Size(cell + 0.5f, cell + 0.5f)
                    )
                }
            }
        }
    }
}
