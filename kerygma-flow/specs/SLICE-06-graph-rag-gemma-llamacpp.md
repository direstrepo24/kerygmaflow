# Spec SDD Light — SLICE-06: Graph-RAG + LLM Local Embebido (`llama.cpp` + `gemma-3-1b-it` Metal)

## 1. Outcome (Qué entrega este Slice)
KerygmaFlow combina **dos rutas complementarias 100% offline**:
1. **Ruta Ultra-Rápida (< 2 ms, Rust puro):**
   - Comandos naturales inmediatos: `"siguiente"`, `"a continuación"`, `"sigamos"`, `"continuemos"`, `"volvamos a la diapositiva"`, `"anterior"`.
   - Citas explícitas (`"Efesios 6:10"`, `"1ª de Tesalonicenses 5:23"`).
   - Similitud por bolsa de palabras (bag-of-words) sobre el texto OCR de la diapositiva `N + 1`.
2. **Ruta Semántica Graph-RAG (~150–250 ms, `llama.cpp` + `gemma-3-1b-it-Q4_K_M.gguf` en Metal GPU):**
   - KerygmaFlow gestiona automáticamente su propio subproceso `llama-server` local (`127.0.0.1:8781`, sin depender de Ollama).
   - Recibe el contexto Graph-RAG compacto: diapositiva actual `N`, diapositiva siguiente `N + 1` (título + resumen OCR), candidatos del subgrafo CSR/`fst` y la frase hablada.
   - Emite JSON estricto (`next_slide`, `return_to_slide`, `project_verse` con cita validada contra `RVR1960.kfb`, `highlight_word`, o `none`). **Gemma nunca genera texto bíblico libre**: solo selecciona la cita y Rust proyecta el versículo exacto zero-copy de `RVR1960.kfb`.

## 2. Invariantes Observables & Gate de Cierre
- [x] `llama-server` instalado vía `brew install llama.cpp` y `gemma-3-1b-it-Q4_K_M.gguf` descargado en `~/.kerygmaflow/models/`.
- [x] Crate `kf-llm-router` compila, levanta/detiene `llama-server` limpiamente y parsea respuestas JSON deterministas.
- [x] Test E2E real: `"Siguiente"` y `"A continuación"` avanzan diapositiva (< 1 ms); `"porque tanto amó Dios"` (sin decir `"mundo"`) infiere **Juan 3:16** vía Gemma 3 1B Metal (488 ms) y proyecta RVR1960 exacta.
- [x] `cargo test --offline` + `build-macos-ffi.sh` + `./gradlew :composeApp:desktopTest` 100% en verde.
- [x] `BOARD.md` actualizado.
