# Spec SDD Light — SLICE-05: PPTX de Imágenes (NotebookLM) + Apple Vision OCR Offline + Proyección de Imágenes

## 1. Outcome (Qué entrega este Slice)
El predicador importa una presentación `.pptx` basada en imágenes (como las exportadas por **NotebookLM**, Canva o Keynote, incluso > 10–50 MB):
1. `kf-importer` extrae en streaming cada imagen (`ppt/slides/_rels/slideN.xml.rels` → `ppt/media/image*`) hacia `~/.kerygmaflow/assets/<sermon_id>/` y lee notas del orador (`ppt/notesSlides/notesSlideN.xml`) si existen.
2. Si una diapositiva no contiene texto XML `<a:t>`, ejecuta **Apple Vision OCR 100% offline** (`~/.kerygmaflow/bin/kf-vision-ocr`, `VNRecognizeTextRequest` en español) para extraer títulos, palabras clave (`KeywordSequence` cues) y citas bíblicas (que poblan automáticamente el subgrafo CSR del sermón).
3. **Audience Stage (macOS Skia)** y **`/stage` (Wi-Fi WebSocket + HTTP `/assets/...`)** proyectan la diapositiva original de NotebookLM a pantalla completa 16:9, y cambian fluidamente a Escritura cuando el predicador cita o menciona un pasaje.

## 2. Invariantes Observables & Gate de Cierre
- [x] `~/.kerygmaflow/bin/kf-vision-ocr` compilado nativamente en Apple Silicon con `swiftc` y framework `Vision`.
- [x] Test E2E en `kf-importer`: un `.pptx` con diapositivas sin texto XML `<a:t>` y con imagen `ppt/media/image1.png` extrae el archivo al directorio de assets y crea `SceneMedia::ImageAsset` con `asset_key` válido.
- [x] `kf-stage-server` sirve `GET /assets/*path` y renderiza `<img>` en `/stage`.
- [x] `AudienceStage.kt` renderiza `ImageAsset` vía Skia `Image.makeFromEncoded`.
- [x] `cargo test --offline` (21/21) + `build-macos-ffi.sh` + `./gradlew :composeApp:desktopTest` 100% en verde.
