# Prerrequisitos y Estrategia de Despliegue (macOS, Windows, Tablets y Proyector WebSocket)

Este documento define qué necesita una iglesia, conferencista o usuario final para ejecutar **KerygmaFlow** en cada plataforma sin fricción técnica, distinguiendo entre el **Modo Base (ultraligero)** y el **Modo IA Completa (Whisper + Gemma 3 1B)**.

---

## 1. Arquitectura de Niveles (Degradación Elegante)

KerygmaFlow **no depende de un LLM para funcionar**:
1. **Nivel 1 — Motor Determinístico + Graph-RAG Zero-Copy (Obligatorio, < 1 ms, ~40 MB RAM):**
   - `RVR1960.kfb` (~4.5 MB, 31,103 versículos por `mmap` + `fst` + subgrafo CSR de la prédica).
   - Resuelve citas exactas (`"1 Tes 5:23"`), comandos de voz (`"siguiente"`, `"volvamos a la diapositiva"`) y citas léxicas fuertes (`"la palabra de Dios es viva y eficaz"` → **Hebreos 4:12** en `< 1 ms`, 0% alucinaciones).
2. **Nivel 2 — Voz Offline (`Whisper` local, ~141 MB):**
   - `ggml-base.bin` para transcripción en tiempo real sin internet.
   - Usa **Metal** en macOS Apple Silicon, **Vulkan/CUDA o CPU AVX2** en Windows.
3. **Nivel 3 — Enrutador Semántico de Paráfrasis (`Gemma 3 1B Q4_K_M`, opcional, ~769 MB):**
   - Resuelve paráfrasis libres (`"porque tanto amó Dios"` → **Juan 3:16**) fundamentado en los top-3 candidatos reales del grafo RVR1960.
   - Si el equipo no tiene GPU o poca RAM, **se deja apagado** y la app sigue operando al 100% con Nivel 1 + Nivel 2.

---

## 2. Prerrequisitos por Plataforma (Usuario Final)

### A. macOS (Apple Silicon M1/M2/M3/M4 — Experiencia Óptima)
- **SO:** macOS 14+ (Sonoma / Sequoia).
- **RAM:** 8 GB mínimo (16 GB recomendado si se usan Whisper + Gemma 3 1B simultáneamente).
- **Instalador (`.dmg` / `.app`):** Empaqueta todo en un solo bundle:
  - Binario nativo `nsh` (`AppKit`, 0% JVM).
  - `RVR1960.kfb` + `ggml-base.bin` + `kf-vision-ocr` (Apple Vision nativo para PPTX de NotebookLM).
  - Binario `llama-server` (compilado con Metal) embebido dentro de `Contents/Resources/bin/` + descarga opcional en 1 clic de `gemma-3-1b-it-Q4_K_M.gguf` (769 MB) si el usuario activa IA semántica.
- **Proyector automático:** Detecta cualquier proyector HDMI/USB-C/AirPlay vía `displays()` y abre la ventana `Stage (16:9)` en `FullScreen` en el segundo monitor automáticamente.

### B. Windows (10 / 11 x64 — Muy común en cabinas de iglesias)
- **SO:** Windows 10 (1903+) o Windows 11 64-bit.
- **RAM:** 8 GB mínimo (16 GB recomendado para Gemma 3 1B).
- **GPU (para Gemma 3 1B y Whisper rápidos):**
  - *Ideal:* NVIDIA (CUDA) o AMD/Intel moderna (Vulkan — `llama.cpp` soporta Vulkan sin instalar CUDA Toolkit!).
  - *Sin GPU dedicada (laptop de oficina con CPU moderno AVX2):* Nivel 1 (Graph-RAG `< 1 ms`) + Whisper CPU funcionan bien; Gemma 3 1B en CPU tarda ~1.2–2.5s por consulta (aceptable como fallback, o desactivable con 1 clic).
- **OCR para PPTX de NotebookLM (solo imágenes):**
  - En macOS usamos Apple Vision (`kf-vision-ocr`).
  - En Windows el instalador debe usar **Windows.Media.Ocr (WinRT nativo de Windows 10/11, 0 dependencias externas)** como equivalente directo de `kf-vision-ocr`.
- **Empaquetado:** Instalador `.msi` / `.exe` (`nsh package` + `llama-server.exe` Vulkan/CPU embebido). El usuario final **nunca instala Homebrew, Rust ni Python**.
- **Proyector automático:** Win32 `displays()` detecta la pantalla extendida (HDMI) y envía `Stage` en pantalla completa igual que en macOS.

### C. Tablets (iPad / Android) y Otros Dispositivos — ¡Por qué el WebSocket `/stage` es clave!
En una tablet (iPad en el púlpito o Android conectado al proyector/TV):
- **Escenario 1 (Recomendado — Cero instalación en proyector/tablet):**
  - El portátil principal (macOS o Windows) corre KerygmaFlow con `kf-stage-server` activo (`http://<IP-LOCAL>:8787/stage`).
  - **Cualquier Smart TV, proyector con navegador, iPad, tablet Android o segunda PC en la misma red Wi-Fi** abre esa URL y recibe las diapositivas, imágenes PPTX (`/assets/*`), versículos RVR1960 y subrayados en tiempo real vía WebSocket (`/ws`), con 0 instalación.
- **Escenario 2 (Tablet como consola principal autónoma):**
  - **iPad (iPadOS 17+, chip M1/M2/A16+):** Soporta `RVR1960.kfb` zero-copy + Whisper CoreML/Metal; para proyector físico requiere AirPlay / USB-C `ExternalDisplay` (ya implementado en `compose-app/iosApp` o vía módulo `nshm` en `nsh`). Gemma 3 1B solo es viable en iPads con **8 GB+ RAM** (M1/M2/M4).
  - **Android Tablet (Android 11+, 6–8 GB+ RAM):** Soporta `RVR1960.kfb` + Whisper + proyección HDMI/Miracast vía `android.app.Presentation` (o WebSocket `/stage` hacia el proyector).
  - **Modo Emulación Tablet en Desktop (`📱 Tablet` en `nsh-app`):** Permite probar el renderizado en proporción `1024×768` directamente desde macOS/Windows y validar el flujo visual junto al cliente web `/stage`.

---

## 3. Resumen de Prerrequisitos para Distribución Real (Checklist de Producto)

| Componente | ¿Qué ve el usuario final? | ¿Requiere instalación manual? |
| :--- | :--- | :--- |
| **App Desktop (`nsh`)** | `.dmg` (macOS) / `.msi` (Windows) | No (1 clic) |
| **Biblia `RVR1960.kfb`** | Incluida en el instalador (~4.5 MB) | No |
| **WebSocket `/stage` (LAN)** | URL + QR listos al abrir la app | No (solo abrir navegador en tablet/TV) |
| **Whisper STT (`ggml-base.bin`)** | Incluido o descarga automática al activar voz (141 MB) | No |
| **Gemma 3 1B + `llama-server`** | Binario `llama-server` embebido; modelo 769 MB opcional bajo demanda | No (opt-in en 1 clic) |
| **OCR NotebookLM PPTX** | Apple Vision (macOS) / WinRT OCR (Windows) | No (nativo del SO) |
