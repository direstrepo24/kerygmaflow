# KerygmaFlow — Tablero de Avances (SDD Light + ODD)

> **Regla SDD Light:** Ningún slice se implementa sin su especificación ligera en `specs/` (contrato + invariantes observables + gate). Ningún ítem se marca `[x]` sin evidencia de compilación y pruebas en verde.

## Estado Global por Slice

| Slice | Spec SDD Light | Estado | Gate Verificado |
| :--- | :--- | :--- | :--- |
| **Slice 0 — Core Zero-Copy** | Core fundacional (`kf-domain`, `kf-bible`, `kf-engine`) | ✅ **DONE** | `cargo test` 10/10 verde (0 warnings) |
| **Slice 1 — Puente UniFFI + Motor Visual CMP (macOS)** | [SLICE-01-ffi-stage-cmp.md](specs/SLICE-01-ffi-stage-cmp.md) | ✅ **DONE** | `cargo test` 11/11 + `libkf_ffi.dylib` (arm64) + `./gradlew :composeApp:desktopTest` verde |
| **Slice 2A — Audio Zero-Copy (`rtrb`) + VAD + STT Offline (macOS)** | [SLICE-02A-audio-stt-macos.md](specs/SLICE-02A-audio-stt-macos.md) | ✅ **DONE** | `cargo test` 13/13 + Whisper Metal dylib + `ggml-base.bin` + `./gradlew :composeApp:desktopTest` verde |
| **Slice 2B — Persistencia `redb` + Proyección `/stage`** | [SLICE-02B-storage-stage-server.md](specs/SLICE-02B-storage-stage-server.md) | ✅ **DONE** | `cargo test` 17/17 (`kf-storage` + `kf-stage-server`) + `./gradlew :composeApp:desktopTest` verde |
| **Slice 3 — Adaptadores Móviles (iOS AirPlay + Android Cast)** | [SLICE-03-mobile-adapters.md](specs/SLICE-03-mobile-adapters.md) | ✅ **DONE** | Adaptadores `iosMain`/`iosApp`, `androidMain`, scripts FFI + `cargo test` 17/17 + `:composeApp:desktopTest` verde |
| **Slice 4A/B — Biblia Completa + Grafo del Guion + RVR1960 por Defecto + Importador PPTX/DOCX/MD** | [SLICE-04-bible-importer-intent.md](specs/SLICE-04-bible-importer-intent.md) | ✅ **DONE** | `RVR1960.kfb` + `RV1909.kfb` (31,102 vers.) + subgrafo CSR + tests E2E 20/20 Rust + Kotlin verde |
| **Slice 5 — PPTX de Imágenes (NotebookLM) + Apple Vision OCR + Proyección de Imágenes** | [SLICE-05-pptx-images-vision-ocr.md](specs/SLICE-05-pptx-images-vision-ocr.md) | ✅ **DONE** | `kf-vision-ocr` (68KB) + streaming PPTX >10MB + `/assets/*` + Skia `ImageAsset` + 21/21 tests Rust + Kotlin verde |
| **Slice 6 — Graph-RAG + Gemma 3 1B Local (`llama.cpp` Metal)** | [SLICE-06-graph-rag-gemma-llamacpp.md](specs/SLICE-06-graph-rag-gemma-llamacpp.md) | ✅ **DONE** | `llama-server` + `gemma-3-1b-it-Q4_K_M.gguf` Metal + E2E `"porque tanto amó Dios"` → Juan 3:16 (488ms) verde |
| **Slice 4C — Inferencia Semántica Local con Gemma (Opcional Ollama/llama.cpp)** | `specs/SLICE-04C-local-llm.md` (próximo) | ⏳ **TODO** | Fallback semántico local para paráfrasis complejas |

---

## Desglose de Tareas

### Slice 0 — Core Zero-Copy
- [x] **S0-01** Workspace Rust (`rust-core/Cargo.toml`) 100% nativo sin dependencias C.
- [x] **S0-02** `kf-domain`: `ThemeConfig` (16B), 4 `TemplateId`, `HighlightStyle`, `StageDelta` (<=24B), `Sermon`/`Scene`/`Cue`, `DecisionTrace` (ODD).
- [x] **S0-03** `kf-bible`: formato binario `.kfb` (`memmap2` + `rkyv` + `fst` + grafo CSR) y generador de 30 versículos RVR1960.
- [x] **S0-04** `kf-bible`: parser determinista de citas simples y rangos en español hablado y numérico.
- [x] **S0-05** `kf-engine`: máquina de estados `N -> N+1` anti-spoiler, histéresis 300ms, lectura continua `idx+1`, `HighlightWord`, `Freeze`/`Undo`.

### Slice 1 — Puente UniFFI + Motor Visual y Templates en macOS
- [x] **S1-01** Spec SDD Light redactada ([SLICE-01-ffi-stage-cmp.md](specs/SLICE-01-ffi-stage-cmp.md)).
- [x] **S1-02** Crate `kf-ffi` con UniFFI (`KerygmaSession`, tipos FFI, `uniffi-bindgen` CLI).
- [x] **S1-03** Script `rust-core/scripts/build-macos-ffi.sh` compilando `libkf_ffi.dylib` (arm64) y generando bindings Kotlin reales.
- [x] **S1-04** `compose-app` (`desktopMain`) con Doble Ventana: `AssistantScreen` + `AudienceStage` (16:9).
- [x] **S1-05** Motor de 4 Templates (`CinematicStory`, `ExpositoryEditorial`, `PureMinimal`, `HighContrastStage`) + controles tipográficos en vivo + resaltado animado palabra por palabra.
- [x] **S1-06** Verificación Gate S1: `cargo test` (11/11) + `build-macos-ffi.sh` + `./gradlew :composeApp:desktopTest` en verde.

### Slice 2A — Audio Zero-Copy (`rtrb`) + VAD + STT Offline en Español (macOS)
- [x] **S2A-01** Spec SDD Light redactada ([SLICE-02A-audio-stt-macos.md](specs/SLICE-02A-audio-stt-macos.md)).
- [x] **S2A-02** Crate `kf-audio-stt`: Ring Buffer SPSC lock-free (`rtrb`), `EnergyVad`, captura CoreAudio (`cpal`) y backend `WhisperStt` (`whisper-rs` + Metal).
- [x] **S2A-03** Exponer `start_listening`, `stop_listening`, `poll_live_events` en `kf-ffi` y regenerar bindings Kotlin.
- [x] **S2A-04** Botón **🎙 Escuchar**, medidor de nivel de voz (VU meter) y subtítulo de transcripción en vivo en `AssistantScreen`.
- [x] **S2A-05** Modelo `ggml-base.bin` local + Gate S2A (`cargo test` + `build-macos-ffi.sh` + `./gradlew :composeApp:desktopTest`) en verde.

### Slice 2B — Persistencia `redb` + Proyección Inalámbrica Universal
- [x] **S2B-01** Spec SDD Light redactada ([SLICE-02B-storage-stage-server.md](specs/SLICE-02B-storage-stage-server.md)).
- [x] **S2B-02** Crate `kf-storage` (`redb`: `active_theme`, presets de `ThemeConfig` y librería de sermones `.kerygma`).
- [x] **S2B-03** Crate `kf-stage-server` (`axum` + WebSocket `/ws` + `/stage` 100% offline + matriz QR).
- [x] **S2B-04** Integración en `kf-ffi` y pestaña **Salida & QR** + presets en `compose-app`.
- [x] **S2B-05** Verificación Gate S2B (`cargo test` 17/17 + `build-macos-ffi.sh` + `./gradlew :composeApp:desktopTest` verde).

### Slice 3 — Adaptadores Móviles (iOS/iPadOS + Android)
- [x] **S3-01** Spec SDD Light redactada ([SLICE-03-mobile-adapters.md](specs/SLICE-03-mobile-adapters.md)).
- [x] **S3-02** Mejora responsive + fullscreen en `/stage` y puente PCM externo en `kf-ffi` (`rtrb`).
- [x] **S3-03** `iosMain` + `iosApp`: AirPlay (`UIWindowScene`), `AVAudioEngine`, AirDrop `.kerygma` y `build-ios-ffi.sh`.
- [x] **S3-04** `androidMain`: `android.app.Presentation` (Cast/Miracast), `AudioRecord` y `build-android-ffi.sh`.
- [x] **S3-05** Verificación Gate S3 (`cargo test` 17/17 + `build-macos-ffi.sh` + `./gradlew :composeApp:desktopTest` verde).

### Slice 4A/B — Biblia Completa + Guardia de Intención + Importador PPTX/DOCX/MD
- [x] **S4-01** Spec SDD Light redactada ([SLICE-04-bible-importer-intent.md](specs/SLICE-04-bible-importer-intent.md)).
- [x] **S4-02** Compilador `.kfb` para Biblia completa en español (**31,102 versículos**) en `~/.kerygmaflow/biblia_es.kfb`.
- [x] **S4-03** `IntentGuard` ("vamos a ver", "en la escritura") + TF-IDF léxico (`amo`, `luz`, `paz`, etc.) para inferir Juan 3:16 sin falsos positivos.
- [x] **S4-04** Crate `kf-importer` (`.pptx`, `.docx`, `.md`, `.txt` → `Sermon` con escenas y citas indexadas).
- [x] **S4-05** Barra de Proyección Manual rápida + botón **📂 PPTX / DOCX / MD** + switch de Guardia de Intención en la consola.
- [x] **S4-06** Verificación Gate S4 (`cargo test` 18/18 + `build-macos-ffi.sh` + `./gradlew :composeApp:desktopTest` verde).
