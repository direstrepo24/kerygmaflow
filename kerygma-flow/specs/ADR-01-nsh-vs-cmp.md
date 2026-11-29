# ADR-01: Native Shell (`nsh.dev`) vs Compose Multiplatform (`compose-app`)

- **Estado:** Experimento validado en rama `exp/nsh-native-ui`
- **Fecha:** 2026-11-29
- **Prototipo verificado:** `kerygma-flow/nsh-app/` (`cargo +nightly build` -> `0` errores, `0` warnings, `4.46s` incremental)

---

## 1. Contexto

KerygmaFlow ya tiene su núcleo 100% en Rust zero-copy (`kf-bible`, `kf-engine`, `kf-audio-stt`, `kf-importer`, `kf-llm-router`, `kf-storage`, `kf-stage-server`).
En la rama `main`, la capa visual en macOS corre sobre **Compose Multiplatform Desktop (JVM + Skiko + UniFFI)**. Aunque funciona y comparte código con Android/iOS, introduce:
1. Arranque de JVM + consumo base de RAM (~180–350 MB solo por JVM/Skia).
2. Capa puente **UniFFI** (copias de strings/structs entre Rust y Kotlin en cada búsqueda o cambio de estado).
3. Gestión de múltiples monitores/proyectores menos directa en Swing/AWT que en AppKit nativo.

Se evaluó **[Native Shell (`nsh.dev`)](https://nsh.dev)** (`longbridge/nsh` v0.7.2, Apache-2.0) para verificar si ofrece una mejora real de rendimiento, simplicidad y estabilidad en macOS (y viabilidad multiplataforma).

---

## 2. Evidencia Empírica del Prototipo (`kerygma-flow/nsh-app`)

Se construyó un prototipo nativo 100% en Rust (`nsh init --template rust`) en `kerygma-flow/nsh-app/src/lib.rs` que conecta **directamente** (sin UniFFI, sin JVM, sin QuickJS) con:
- `kf-bible::BibleStore` (`~/.kerygmaflow/bibles/RVR1960.kfb`, 31,103 versículos por `mmap`).
- `kf-domain::TemplateId` (4 plantillas visuales: Cinematic, Editorial, Minimal, High Contrast).
- `kf-llm-router::GemmaRouterHandle` (Gemma 3 1B Metal en `127.0.0.1:8781`) con **badge de estado inequívoco** (`● Gemma 1B ACTIVO` / `◌ Iniciando...` / `⚠ Error` / `○ Inactivo`).
- **Dos `NSWindow` nativas de macOS** (`"main"` Asistente + `"stage"` Proyector 16:9) compartiendo exactamente los mismos `Signal<T>` reactivos en Rust + detección reactiva de monitores conectados (`displays()`).

---

## 3. Comparativa Técnica

| Dimensión | Compose Multiplatform (`main`) | Native Shell `nsh.dev` (`exp/nsh-native-ui`) | Ganador |
| :--- | :--- | :--- | :--- |
| **Runtime en macOS** | JVM + Skia/Skiko + `.dylib` UniFFI | Binario nativo macOS arm64 (**AppKit + Core Animation**, 0% JVM, 0% WebView) | **`nsh`** |
| **Integración con `rust-core`** | Requiere generar bindings UniFFI + copiar datos por FFI en cada llamada | **Llamada directa Rust-a-Rust zero-copy** (mismo espacio de memoria) | **`nsh`** |
| **Arranque y memoria** | ~1.5–3s arranque JVM, ~200–350 MB RAM base | Arranque instantáneo (<200 ms), ~25–50 MB RAM base | **`nsh`** |
| **Multi-ventana y Proyector HDMI** | `Window` sobre Swing/AWT; asignar monitor secundario es manual | `app_window().display(id).default_mode(FullScreen)` + `displays()` reactivo ante conexión/desconexión HDMI | **`nsh`** |
| **Compilación incremental** | Gradle + Kotlin + UniFFI script (~10–25s) | `cargo +nightly build` (**4.46s** en el prototipo) | **`nsh`** |
| **Madurez y Toolchain** | Estable (Kotlin 2.x + CMP 1.7+, ecosistema maduro) | Joven (`v0.7.2`, requiere **rustc >= 1.97** — hoy `nightly` o `rustup update stable`) | **CMP** |
| **iOS AirPlay (`ExternalDisplay`) y Android `Presentation`** | Implementado explícitamente en `iosApp` y `androidMain` | `nsh` corre en iOS/Android, pero proyectar una segunda escena independiente vía AirPlay / `android.app.Presentation` requiere extensión nativa `nshm` | **CMP** |
| **Gráficos avanzados (Skia shaders, QR canvas, animaciones ricas)** | Completo (Canvas Skia, animaciones Compose) | Tiene `canvas()`, `svg()`, `AnimatedValue`, pero API más joven y menos documentación de terceros | **CMP** |

---

## 4. Hallazgos Críticos (Sin Adornos)

### Ventajas reales de `nsh.dev` para KerygmaFlow
1. **Elimina por completo la fricción Rust ↔ UI en Desktop:** No más `build-macos-ffi.sh`, no más bugs de KDoc en UniFFI, no más JVM compitiendo por RAM con **Whisper Metal + Gemma 3 1B Metal** (ambos en GPU/memoria unificada).
2. **Multi-monitor nativo (`displays()`):** Ideal para iglesias/conferencias donde se conecta un proyector HDMI/USB-C en vivo; la ventana `stage` puede enviarse a `displays()[1]` en `FullScreen` con 1 línea de Rust.
3. **Estado reactivo en tiempo real sin lag:** El estado de Gemma (`Off | Starting | Active | Error`) y el versículo proyectado viven en `Signal<T>` compartidos entre las dos ventanas nativas.

### Riesgos y trade-offs de `nsh.dev`
1. **MSRV agresivo (`rustc 1.97`):** `nsh 0.7.2` exige `rustc >= 1.97` (el `stable` instalado en esta máquina era `1.90.0`; compiló sin problemas con `nightly 1.101.0`).
2. **Riesgo de API pre-1.0:** `nsh` está en `0.7.2` y evoluciona rápido; puede haber cambios menores entre versiones `0.7 -> 0.8`.
3. **Proyección móvil secundaria:** En macOS/Windows/Linux `nsh` es excelente para doble ventana; en iOS/Android la salida por proyector externo (AirPlay / `Presentation`) seguirá necesitando un módulo nativo (`nshm`) o usar el Stage WebSocket (`/stage`) ya construido en `kf-stage-server`.

---

## 5. Recomendación Arquitectónica

**Estrategia recomendada: "Rust Core Único + Evaluar migración de Desktop a `nsh`"**
1. **Mantener `rust-core` como fuente única de verdad** (ya demostrado: ambos frontends, `compose-app` y `nsh-app`, consumen los mismos crates sin duplicar lógica de negocio).
2. **Para Desktop (macOS/Windows/Linux):** `nsh.dev` sí entrega una mejora tangible en rendimiento, RAM (dejando más memoria unificada libre para Whisper + Gemma 3 1B), arranque instantáneo y control nativo de proyector HDMI. Si la prueba visual en `exp/nsh-native-ui` te convence, vale la pena portar allí las funciones completas (importador PPTX, micrófono Whisper, guion de escenas y servidor `/stage`).
3. **Mantener `main` estable** con `compose-app` hasta que `nsh-app` alcance paridad funcional completa (audio + PPTX + guion).
