# Spec SDD Light — SLICE-01: Puente UniFFI + Motor Visual CMP (macOS)

## 1. Outcome (Qué entrega este Slice)
Un predicador en macOS (Apple Silicon) abre **KerygmaFlow** y ve **dos ventanas simultáneas**:
1. **Consola del Predicador (`AssistantScreen`):** Simulador de voz por texto, control de escenas, botones `Congelar`, `Deshacer`, `Limpiar Overlay`, panel de **Theming en vivo** y bitácora ODD (`DecisionTrace`).
2. **Escenario de Audiencia (`AudienceStage`, 16:9 limpio):** Proyecta escenas y **versículos/porciones RVR1960** leídos desde el binario `.kfb` zero-copy en Rust a través de **UniFFI**, aplicando cualquiera de los **4 templates**, ajuste tipográfico en tiempo real (auto-fit para porciones largas vs. versículos cortos) y resaltado animado palabra por palabra.

## 2. Contrato de Frontera (`kf-ffi` / UniFFI)

### Tipos Exportados (Solo Deltas y DTOs livianos)
- `FfiTemplateId`: `CinematicStory | ExpositoryEditorial | PureMinimal | HighContrastStage`
- `FfiFontFamily`: `EditorialSerif | GeometricSans | DisplaySerif | ClassicSans`
- `FfiTextAlignment`: `Left | Center | Right`
- `FfiHighlightStyle`: `UnderlineAnimated | WarmGlow | FocusDim`
- `FfiThemeConfig`: `{ template_id, font_family, font_scale, line_height, safe_margin, alignment, highlight_style }`
- `FfiStageDelta`: `JumpToScene(u32) | HighlightWord(u16) | ShowPassage(u32, u32) | UpdateTheme(FfiThemeConfig) | ClearOverlay | Freeze(bool)`
- `FfiDecisionTrace`: `{ timestamp_ms, scene_before, scene_after, reason, deltas }`
- `FfiVerse`: `{ id, book_name, chapter, verse, text }`
- `FfiSceneSummary`: `{ index, title, media_kind, subtitle }`

### Objeto `KerygmaSession` (Thread-safe con `Mutex` interno solo en la frontera FFI)
- `KerygmaSession::new_demo(kfb_path: String, hysteresis_ms: u64)` — Genera `.kfb` RVR1960 si no existe, lo mapea con `memmap2` y carga el sermón demo.
- `ingest_transcript(transcript: String, confidence: f32, timestamp_ms: u64) -> FfiDecisionTrace`
- `update_theme(theme: FfiThemeConfig, timestamp_ms: u64) -> FfiDecisionTrace`
- `set_freeze(frozen: bool, timestamp_ms: u64) -> FfiDecisionTrace`
- `undo(timestamp_ms: u64) -> Option<FfiDecisionTrace>`
- `manual_jump(scene_id: u32, timestamp_ms: u64) -> Option<FfiDecisionTrace>`
- `clear_overlay(timestamp_ms: u64) -> FfiDecisionTrace`
- `get_passage_verses(start_id: u32, end_id: u32) -> Result<Vec<FfiVerse>, FfiError>`
- `get_scenes() -> Vec<FfiSceneSummary>`
- `get_current_theme() -> FfiThemeConfig`

## 3. Contrato Visual CMP (`compose-app`)
- **Motor de 4 Templates (`features/theming/`):**
  1. `CinematicStory`: Fondo oscuro profundo (`#0B0E14`), viñeta radial suave, Serif editorial, resaltado ámbar/dorado (`#F5B942`).
  2. `ExpositoryEditorial`: Fondo papel crema (`#F7F3EA`), tinta grafito (`#1E2229`), jerarquía limpia con numeración discreta de versos y foco `FocusDim`.
  3. `PureMinimal`: Negro puro (`#000000`) / blanco puro (`#FFFFFF`), tipografía limpia sin ornamentos.
  4. `HighContrastStage`: Fondo negro carbón, contraste máximo (`#FFFFFF` + acento `#FFE047`), escala tipográfica agresiva y sombra suave para auditorios iluminados.
- **Auto-fit de Porciones:** Escala dinámica basada en cantidad de palabras (`short <= 25 palabras`, `medium 26..60`, `long > 60`) multiplicada por `ThemeConfig.font_scale`.
- **Resaltado Animado:** `animateColorAsState` / `animateFloatAsState` para `WarmGlow`, `UnderlineAnimated` y `FocusDim`.

## 4. Invariantes Observables & Gate de Cierre
- [x] `cargo test --offline` en `rust-core` pasa 100% (11/11 incluyendo `kf-ffi`).
- [x] `rust-core/scripts/build-macos-ffi.sh` genera `libkf_ffi.dylib` (aarch64) y bindings Kotlin en `compose-app/composeApp/src/desktopMain/kotlin/uniffi/kf_ffi/kf_ffi.kt`.
- [x] `./gradlew :composeApp:desktopTest` compila en verde enlazando `kf_ffi.kt` + JNA y ejecuta la prueba real Kotlin ↔ Rust `.dylib`.
- [x] Se actualiza `BOARD.md` marcando S1-02..S1-06 como completados.
