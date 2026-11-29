# Spec SDD Light — SLICE-03: Adaptadores Móviles (iOS/iPadOS AirPlay + Android Cast/Presentation)

## 1. Outcome (Qué entrega este Slice)
Extiende la misma base de código **KerygmaFlow** (Core Rust + UI Compose Multiplatform `commonMain`) a **iPadOS/iOS** y **Android**, manteniendo el principio de **pantalla externa real (NO mirroring)** y **audio zero-copy**:
1. **iOS / iPadOS (`iosMain` + `iosApp`):**
   - Pantalla externa inalámbrica vía AirPlay/HDMI usando `UIWindowSceneSessionRoleExternalDisplayNonInteractive` (`ExternalStageSceneDelegate.swift`).
   - Captura de micrófono vía `AVAudioEngine` (16 kHz mono PCM) alimentando el core Rust (`kf-audio-stt` / `rtrb`).
   - Recepción de paquetes `.kerygma` vía **AirDrop** (`Info.plist` UTI + `AirDropImporter.swift`).
   - Script `rust-core/scripts/build-ios-ffi.sh` generando `KerygmaFlowFFI.xcframework` + bindings Swift UniFFI.
2. **Android (`androidMain`):**
   - Pantalla externa vía Cast/Miracast/HDMI usando `android.app.Presentation` + `DisplayManager` (`StagePresentation.kt`) renderizando el mismo `AudienceStage` CMP.
   - Captura de micrófono vía `android.media.AudioRecord` (16 kHz mono PCM) alimentando el core Rust.
   - Script `rust-core/scripts/build-android-ffi.sh` generando `.so` (`arm64-v8a`) + bindings Kotlin UniFFI.
3. **Mejora continua `/stage`:**
   - Renderizado responsive en móvil vertical y proyector 16:9 (tipografía fluida `clamp()`, soporte pantalla completa con doble toque, transiciones más nítidas en resaltado).

## 2. Invariantes Observables & Gate de Cierre
- [x] `stage_html.rs` actualizado con diseño responsive móvil/auditorio y fullscreen.
- [x] `kf-ffi` expone ingesta externa de audio PCM (`start_external_audio`, `push_external_audio_pcm`, `stop_listening`) reutilizando `rtrb` + `EnergyVad` + `WhisperStt` en Rust.
- [x] Adaptadores `iosMain`/`iosApp`, `androidMain` y scripts FFI (`build-ios-ffi.sh`, `build-android-ffi.sh`) creados y documentados.
- [x] `cargo test --offline` (17/17 verde) + `build-macos-ffi.sh` + `./gradlew :composeApp:desktopTest` (`BUILD SUCCESSFUL`).
- [x] `BOARD.md` actualizado con Slice 3 completado.
