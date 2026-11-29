# Spec SDD Light — SLICE-02A: Audio Zero-Copy (`rtrb`) + VAD + STT Offline en Español (macOS)

## 1. Outcome (Qué entrega este Slice)
El predicador pulsa **"Escuchar (Micrófono)"** en la consola de **KerygmaFlow** en macOS y habla normalmente en español (*"abramos en Efesios uno del veintidós al veintitrés"*, *"Jehová es mi pastor..."*). Sin tocar el teclado ni llamar APIs en la nube:
1. El micrófono captura audio PCM en tiempo real sin bloqueos vía **Ring Buffer SPSC lock-free (`rtrb`)**.
2. El hilo de procesamiento en Rust resamplea a **16 kHz mono**, detecta actividad de voz (**VAD**) y envía los segmentos activos a **Whisper (`whisper-rs` con aceleración Metal en Apple Silicon)** 100% offline en español.
3. Cada transcripción entra automáticamente a `KerygmaEngine::ingest_transcript(...)`, emitiendo `StageDelta`s que actualizan el **Audience Stage (16:9)** y la bitácora **ODD Trace** en tiempo real, mostrando además el nivel de micrófono (VU meter) y el último texto reconocido.

## 2. Contrato Arquitectónico (`kf-audio-stt`)
- **Ruta crítica lock-free:**
  - `AudioRingBuffer` respaldado por `rtrb::RingBuffer<f32>` pre-asignado (capacidad 160,000 muestras = 10s a 16kHz).
  - El callback de `cpal` (CoreAudio) hace **cero allocs y cero locks**: solo convierte a mono `f32`, aplica downsampling incremental a 16kHz y llama `producer.push(sample)` (descartando silenciosamente si se llena, nunca bloqueando).
- **VAD (Voice Activity Detection):**
  - `EnergyVad` determinista por ventanas de 20ms (320 muestras a 16kHz): umbral RMS configurable (`speech_threshold`), *hangover* de silencio (~400ms) para cerrar frases y emisión parcial cada ~1.5s durante habla continua para baja latencia.
- **STT Offline Enchufable (`SttEngine` trait):**
  - `WhisperStt` (feature `whisper`, `whisper-rs` + `metal` en macOS): carga `ggml-base.bin` local (`~/.kerygmaflow/models/ggml-base.bin`), fuerza idioma `"es"`, prompt inicial bíblico (*"Efesios, Salmos, Juan, Corintios, Filipenses, Romanos, versículo, capítulo"* para maximizar precisión en libros de la Biblia).
  - `MockStt`: backend determinista para pruebas unitarias ODD sin modelo ni hardware de micrófono.

## 3. Contrato FFI & UI (`kf-ffi` + `compose-app`)
- Nuevos métodos en `KerygmaSession`:
  - `start_listening(model_path: String) -> Result<(), FfiError>`
  - `stop_listening() -> Result<(), FfiError>`
  - `is_listening() -> bool`
  - `poll_live_events() -> Result<FfiLiveSnapshot, FfiError>` (retorna `{ is_listening, mic_level_rms, last_transcript, new_traces }` para refresco reactivo a 30Hz en Compose sin bloquear el hilo UI).
- En `AssistantScreen`:
  - Botón prominente **"🎙 Escuchar"** / **"⏹ Detener Mic"** en el header + barra de nivel de voz (VU meter) + subtítulo en vivo con lo último que entendió el motor.

## 4. Invariantes Observables & Gate de Cierre
- [x] `cargo test --offline` pasa 100% incluyendo tests lock-free de `rtrb` + `EnergyVad` + pipeline `kf-audio-stt` con `MockStt`.
- [x] `libkf_ffi.dylib` compila en `--release` con `whisper-rs` + **Metal** en Apple Silicon y regenera `kf_ffi.kt`.
- [x] Modelo `ggml-base.bin` descargado localmente en `~/.kerygmaflow/models/ggml-base.bin`.
- [x] `./gradlew :composeApp:desktopTest` pasa 100% en verde y la app arranca con botón **🎙 Escuchar** funcional.
- [x] `BOARD.md` actualizado con resultados verificados.
