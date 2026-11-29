# Spec SDD Light — SLICE-02B: Persistencia `redb` + Proyección Inalámbrica `/stage` (WebSocket + QR)

## 1. Outcome (Qué entrega este Slice)
1. **Persistencia 100% Rust (`kf-storage` con `redb`):**
   - El `ThemeConfig` activo, los presets visuales nombrados y los sermones/manifiestos `.kerygma` se guardan localmente en `~/.kerygmaflow/kerygma.redb` (cero SQLite, cero C).
   - Al cerrar y abrir KerygmaFlow, el último tema visual elegido se restaura automáticamente.
2. **Proyección Inalámbrica Universal (`kf-stage-server` con `axum` + WebSocket):**
   - Desde la pestaña **"Salida & QR"** en la consola, el predicador activa el servidor local Wi-Fi (`http://<LAN_IP>:8765/stage`) y escanea el **código QR** desde cualquier navegador (TV, proyector inalámbrico, tablet o portátil en la misma red).
   - `/stage` replica en tiempo real (`< 15 ms` en LAN) la escena activa, el pasaje bíblico, el resaltado palabra por palabra y cualquiera de los **4 Templates + `ThemeConfig`** sin dependencias de internet.

## 2. Contrato de Crates
- **`kf-storage`:**
  - `KerygmaStorage::open(path)` — crea/abre tablas `kv_meta`, `theme_presets`, `sermons`.
  - `save_active_theme(&ThemeConfig)` / `load_active_theme() -> Option<ThemeConfig>`
  - `save_theme_preset(name, &ThemeConfig)` / `list_theme_presets() -> Vec<(String, ThemeConfig)>`
  - `save_sermon(&Sermon)` / `load_sermon(id) -> Option<Sermon>` / `list_sermons() -> Vec<Sermon>`
- **`kf-stage-server`:**
  - `StageBroadcastPayload` (JSON compacto sincronizado por WebSocket): `{ translation, scene_title, scene_subtitle, passage_ref, verses, highlighted_words, theme }`.
  - `StageServerHandle::start(bind_port: u16, initial_payload)` -> levanta `axum` (`GET /stage`, `GET /ws`, `GET /health`), detecta IP LAN y genera matriz QR (`qrcode`).
  - `publish(payload)` -> difunde instantáneamente a todos los clientes `/ws` conectados.
- **`kf-ffi` + `compose-app`:**
  - `save_theme_preset`, `list_theme_presets`, `start_stage_server`, `stop_stage_server`, `stage_server_info`.
  - Panel `OutputControlPanel` con QR renderizado en Canvas Compose + selector de presets en `ThemeControlPanel`.

## 3. Invariantes Observables & Gate de Cierre
- [x] `cargo test` pasa 100% en `kf-storage` (persistencia y recarga en `redb`) y `kf-stage-server` (`GET /stage` + broadcast WebSocket `< 15 ms`).
- [x] `build-macos-ffi.sh` compila `libkf_ffi.dylib` y regenera `kf_ffi.kt`.
- [x] `./gradlew :composeApp:desktopTest` pasa 100% en verde.
- [x] `BOARD.md` actualizado con Slice 2B `✅ DONE`.
