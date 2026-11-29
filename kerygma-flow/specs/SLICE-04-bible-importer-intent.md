# Spec SDD Light — SLICE-04: Biblia Completa (31k versículos `.kfb`) + Guardia de Intención + Proyección Manual + Importador PPTX/DOCX/MD

## 1. Outcome (Qué entrega este Slice)
1. **Biblia Completa en Español (66 libros, ~31,102 versículos → `.kfb` zero-copy):**
   - Compilador `kf-bible-compile` que convierte un JSON estándar de Biblia en español a un binario `.kfb` (`memmap2` + `rkyv` + `fst` + CSR) en `~/.kerygmaflow/biblia_es.kfb`.
   - `KerygmaSession` abre automáticamente `biblia_es.kfb` si existe (con fallback al corpus de 30 versículos).
2. **Guardia de Intención (`IntentGuard`) + Inferencia Léxica Mejorada:**
   - Para evitar cambios accidentales de diapositiva mientras el predicador habla libremente, el buscador por idea (`fst`) se activa cuando detecta frases disparadoras de intención (*"vamos a ver"*, *"en la escritura"*, *"la biblia dice"*, *"la palabra dice"*, *"como está escrito"*, *"leamos"*, *"abramos"*, *"dice el señor"*, *"dice dios"*) o citas textuales largas (≥ 4 palabras clave).
   - Incluye palabras bíblicas cortas de 3 letras (`amo`, `luz`, `paz`, `rey`, `ley`, `voz`, `pan`) para que *"en la escritura dice que tanto amó Dios al mundo"* infiera **Juan 3:16** en `< 1 ms`.
   - Switch en consola **"Solo con frase disparadora"** (activado por defecto).
3. **Proyección Manual Rápida en Consola (`Quick Scripture Bar`):**
   - Campo de entrada rápida en la consola para escribir una cita (`"Juan 3:16"`, `"Salmos 23:1-4"`, `"Filipenses 4:13"`) o frase clave y proyectarla al instante en **Audience Stage** y **`/stage` Wi-Fi**.
4. **Importador de Guion desde Documento / Presentación (`kf-importer`):**
   - Soporta **`.pptx` (PowerPoint)**, **`.docx` (Word)**, **`.md`** y **`.txt`**.
   - Extrae diapositivas/secciones, detecta e indexa automáticamente todas las citas bíblicas contra el `.kfb`, genera `Sermon` con escenas y cues, lo persiste en `redb` y lo carga en vivo desde el botón **"📂 Cargar PPTX / DOCX / MD"**.

## 2. Invariantes Observables & Gate de Cierre
- [x] `~/.kerygmaflow/biblia_es.kfb` compilado con 66 libros y **31,102 versículos** consultables en O(1) zero-copy.
- [x] Test ODD: `"tanto amó Dios al mundo"` con disparador `"en la escritura"` infiere **Juan 3:16**; conversación casual sin disparador devuelve `NoMatch` (cero cambios accidentales).
- [x] Test ODD en `kf-importer`: archivo `.pptx` (ZIP + `ppt/slides/slide*.xml`) y `.md` generan un `Sermon` con escenas y pasajes indexados.
- [x] `cargo test --offline` (18/18) + `build-macos-ffi.sh` + `./gradlew :composeApp:desktopTest` 100% en verde.
- [x] `BOARD.md` actualizado.
