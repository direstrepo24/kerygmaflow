//! KerygmaFlow Native macOS/Desktop App powered by `nsh` (Native Shell).
//!
//! 0% JVM · 0% UniFFI · 0% WebView · 0% QuickJS.
//! Full feature parity with Compose Multiplatform, directly linked to `KerygmaSession`:
//! - PPTX/DOCX/MD/TXT import (including NotebookLM image slides + Apple Vision OCR + CSR subgraph)
//! - Whisper Metal live microphone STT + voice commands + emphasis highlights
//! - 2-stage Graph-RAG (`RVR1960.kfb` FST/CSR retrieval + grounded Gemma 3 1B Metal reranker)
//! - Dual native `NSWindow`s (`Assistant` + `Stage 16:9`) + automatic external display detection
//! - Built-in Wi-Fi WebSocket `/stage` server (`kf-stage-server`) for tablets, Windows & projectors
//! - Tablet emulation mode (`1024x768`) + 4 visual templates + Blackout + Freeze + Undo.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kf_ffi::{
    FfiSceneSummary, FfiStageDelta, FfiTemplateId, FfiThemeConfig, FfiVerse, FfiVerseSuggestion,
    KerygmaSession, default_theme_for_template,
};
use nsh_core::desktop::WindowMode;
use nsh_core::element::desktop::{displays, window as app_window};
use nsh_core::element::{ImageSrc, input};
use nsh_core::file_dialog::OpenDialog;
use nsh_core::prelude::*;

type RgbaSlideCache = Arc<Mutex<HashMap<String, Option<(u32, u32, Arc<[u8]>)>>>>;

fn load_slide_rgba(cache: &RgbaSlideCache, path: &str) -> Option<(u32, u32, Arc<[u8]>)> {
    if let Ok(guard) = cache.lock() {
        if let Some(cached) = guard.get(path) {
            return cached.clone();
        }
    }
    let decoded = image::open(path).ok().map(|img| {
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        let bytes: Arc<[u8]> = Arc::from(rgba.into_raw().into_boxed_slice());
        (w, h, bytes)
    });
    if let Ok(mut guard) = cache.lock() {
        guard.insert(path.to_owned(), decoded.clone());
    }
    decoded
}

#[derive(Clone, Debug, PartialEq)]
struct ProjectedPassage {
    reference: String,
    verses: Vec<FfiVerse>,
    translation: String,
    highlighted_words: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq)]
enum GemmaState {
    Off,
    Starting,
    Active(String),
    Error(String),
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn home_dir() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".to_owned()))
}

fn color_from_rgb(c: u32) -> Hsla {
    rgb(c).into()
}

fn template_label(kind: FfiTemplateId) -> &'static str {
    match kind {
        FfiTemplateId::CinematicStory => "Cinematic",
        FfiTemplateId::ExpositoryEditorial => "Editorial",
        FfiTemplateId::PureMinimal => "Minimal",
        FfiTemplateId::HighContrastStage => "High Contrast",
    }
}

fn template_palette(kind: FfiTemplateId) -> (u32, u32, u32) {
    match kind {
        FfiTemplateId::CinematicStory => (0x0B0E14, 0xF8FAFC, 0xF59E0B),
        FfiTemplateId::ExpositoryEditorial => (0xFAF7F2, 0x1C1917, 0xB45309),
        FfiTemplateId::PureMinimal => (0x09090B, 0xFAFAFA, 0x38BDF8),
        FfiTemplateId::HighContrastStage => (0x000000, 0xFFFFFF, 0xFACC15),
    }
}

fn format_passage_ref(verses: &[FfiVerse]) -> String {
    let (Some(first), Some(last)) = (verses.first(), verses.last()) else {
        return String::new();
    };
    if first.chapter == last.chapter && first.verse == last.verse {
        format!("{} {}:{}", first.book_name, first.chapter, first.verse)
    } else if first.chapter == last.chapter {
        format!(
            "{} {}:{}-{}",
            first.book_name, first.chapter, first.verse, last.verse
        )
    } else {
        format!(
            "{} {}:{}-{}:{}",
            first.book_name, first.chapter, first.verse, last.chapter, last.verse
        )
    }
}

#[native_module("kerygmaflow/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// Shared 16:9 Stage Surface rendered both inside the Assistant live preview
/// and inside the dedicated native `Stage` window (or Tablet emulation window).
fn render_stage_surface(
    projected: Signal<Option<ProjectedPassage>>,
    scenes: Signal<Vec<FfiSceneSummary>>,
    active_scene_idx: Signal<u32>,
    template: Signal<FfiTemplateId>,
    blackout: Signal<bool>,
    img_cache: RgbaSlideCache,
    is_preview: bool,
) -> impl IntoElement {
    let base_text_size = if is_preview { 16.0 } else { 42.0 };
    let ref_text_size = if is_preview { 12.0 } else { 22.0 };

    view()
        .flex_1()
        .items_center()
        .justify_center()
        .bg(move || {
            if blackout.get() {
                color_from_rgb(0x000000)
            } else {
                let (bg, _, _) = template_palette(template.get());
                color_from_rgb(bg)
            }
        })
        .child(dynamic(move || {
            if blackout.get() {
                return view()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .child(
                        text(if is_preview { "BLACKOUT ACTIVO" } else { "" })
                            .text_size(px(12.0))
                            .text_color(color_from_rgb(0x475569)),
                    )
                    .into_element();
            }

            let (_, fg, accent) = template_palette(template.get());

            // Priority 1: Active Scripture Passage overlay
            if let Some(p) = projected.get() {
                let combined: String = p
                    .verses
                    .iter()
                    .map(|v| v.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                return view()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .p(px(if is_preview { 18.0 } else { 64.0 }))
                    .gap(px(if is_preview { 8.0 } else { 24.0 }))
                    .child(
                        text(format!("«{combined}»"))
                            .text_size(px(base_text_size))
                            .text_color(color_from_rgb(fg)),
                    )
                    .child(
                        text(format!("— {} ({})", p.reference, p.translation))
                            .text_size(px(ref_text_size))
                            .text_color(color_from_rgb(accent)),
                    )
                    .into_element();
            }

            // Priority 2: Active Scene (ImageAsset slide from PPTX or Text scene)
            let sc_list = scenes.get();
            let idx = active_scene_idx.get() as usize;
            if let Some(scene) = sc_list.get(idx) {
                if let Some(ref img_path) = scene.image_path {
                    if !img_path.is_empty() {
                        if let Some((w, h, pixels)) = load_slide_rgba(&img_cache, img_path) {
                            let src = ImageSrc::rgba(w, h, pixels);
                            return view()
                                .flex_1()
                                .w_full()
                                .h_full()
                                .items_center()
                                .justify_center()
                                .child(
                                    image(src)
                                        .flex_1()
                                        .w_full()
                                        .h_full()
                                        .object_fit(ResizeMode::Contain),
                                )
                                .into_element();
                        }
                    }
                }
                return view()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .p(px(if is_preview { 18.0 } else { 64.0 }))
                    .gap(px(if is_preview { 8.0 } else { 20.0 }))
                    .child(
                        text(scene.title.clone())
                            .text_size(px(if is_preview { 18.0 } else { 46.0 }))
                            .text_color(color_from_rgb(fg)),
                    )
                    .child(
                        text(scene.subtitle.clone())
                            .text_size(px(if is_preview { 12.0 } else { 24.0 }))
                            .text_color(color_from_rgb(accent)),
                    )
                    .into_element();
            }

            view()
                .flex_1()
                .items_center()
                .justify_center()
                .child(
                    text("KerygmaFlow Native Stage")
                        .text_size(px(if is_preview { 16.0 } else { 36.0 }))
                        .text_color(color_from_rgb(fg)),
                )
                .into_element()
        }))
}

#[component]
pub fn App() -> impl IntoElement {
    let kfb_path = home_dir().join(".kerygmaflow/bibles/RVR1960.kfb");
    let session = KerygmaSession::new_demo(kfb_path.to_string_lossy().into_owned(), 700)
        .expect("Failed to initialize KerygmaSession");

    // Auto-start Wi-Fi WebSocket /stage server on port 8787 so tablets/projectors can connect right away
    let initial_ws_url = session
        .start_stage_server(8787)
        .ok()
        .map(|info| info.url);

    let initial_scenes = session.get_scenes().unwrap_or_default();
    let initial_versions = session.list_bible_versions();
    let initial_translation = session.translation();
    let initial_verse_count = session.verse_count();
    let initial_theme: FfiThemeConfig = session
        .get_current_theme()
        .unwrap_or_else(|_| default_theme_for_template(FfiTemplateId::CinematicStory));

    let query = signal(String::new());
    let suggestions = signal(Vec::<FfiVerseSuggestion>::new());
    let scenes = signal(initial_scenes);
    let active_scene_idx = signal(0_u32);
    let projected = signal(Option::<ProjectedPassage>::None);
    let img_cache: RgbaSlideCache = Arc::new(Mutex::new(HashMap::new()));
    let template = signal(initial_theme.template_id);
    let blackout = signal(false);
    let frozen = signal(false);
    let stage_open = signal(true);
    let tablet_emulation = signal(false);
    let gemma_state = signal(GemmaState::Off);
    let listening = signal(false);
    let live_transcript = signal(String::new());
    let versions = signal(initial_versions);
    let active_version = signal(initial_translation);
    let scope_size = signal(session.sermon_scope_size());
    let ws_url = signal(initial_ws_url);
    let status_line = signal(format!(
        "Listo · {} versículos · 0% JVM · WebSocket /stage activo",
        initial_verse_count
    ));

    // Apply deltas returned by KerygmaSession into reactive UI signals
    let apply_deltas = {
        let sess = session.clone();
        move |deltas: &[FfiStageDelta]| {
            for d in deltas {
                match d {
                    FfiStageDelta::JumpToScene { scene_id } => {
                        active_scene_idx.set(*scene_id);
                        projected.set(None);
                        blackout.set(false);
                    }
                    FfiStageDelta::ShowPassage { start_id, end_id } => {
                        if let Ok(verses) = sess.get_passage_verses(*start_id, *end_id) {
                            let reference = format_passage_ref(&verses);
                            projected.set(Some(ProjectedPassage {
                                reference,
                                verses,
                                translation: sess.translation(),
                                highlighted_words: Vec::new(),
                            }));
                            blackout.set(false);
                        }
                    }
                    FfiStageDelta::ClearOverlay => {
                        projected.set(None);
                    }
                    FfiStageDelta::Freeze { frozen: f } => {
                        frozen.set(*f);
                    }
                    FfiStageDelta::HighlightWord { word_index } => {
                        projected.update(|opt| {
                            if let Some(p) = opt {
                                if !p.highlighted_words.contains(word_index) {
                                    p.highlighted_words.push(*word_index);
                                }
                            }
                        });
                    }
                    FfiStageDelta::UpdateTheme { .. } => {}
                }
            }
        }
    };

    // Poll live microphone STT events every 250ms while listening
    {
        let sess = session.clone();
        let apply = apply_deltas.clone();
        let _timer = set_interval(Duration::from_millis(250), move || {
            if !listening.get() {
                return;
            }
            if let Ok(snap) = sess.poll_live_events() {
                if let Some(ref txt) = snap.last_transcript {
                    if !txt.is_empty() {
                        live_transcript.set(txt.clone());
                    }
                }
                for tr in &snap.new_traces {
                    apply(&tr.deltas);
                    if !tr.deltas.is_empty() {
                        status_line.set(format!("🎙 Voz → {:?}", tr.reason));
                    }
                }
            }
        });
    }

    // Search helper (two-tier: sermon CSR scope first, then full RVR1960)
    let run_search = {
        let sess = session.clone();
        move |q: &str| {
            let trimmed = q.trim();
            if trimmed.is_empty() {
                suggestions.set(Vec::new());
                return;
            }
            if let Ok(found) = sess.suggest_verses(trimmed.to_owned(), 6) {
                suggestions.set(found);
            }
        }
    };

    // Toggle Gemma 3 1B Metal
    let toggle_gemma = {
        let sess = session.clone();
        move || {
            match gemma_state.get() {
                GemmaState::Starting => return,
                GemmaState::Active(_) => {
                    let _ = sess.stop_llm_router();
                    gemma_state.set(GemmaState::Off);
                    status_line.set("Gemma 3 1B detenido".to_owned());
                    return;
                }
                GemmaState::Off | GemmaState::Error(_) => {}
            }
            gemma_state.set(GemmaState::Starting);
            status_line.set("Iniciando llama-server + Gemma 3 1B Metal...".to_owned());
            let sess_bg = sess.clone();
            spawn(async move {
                let model = home_dir()
                    .join(".kerygmaflow/models/gemma-3-1b-it-Q4_K_M.gguf")
                    .to_string_lossy()
                    .into_owned();
                let res = blocking(move || sess_bg.start_llm_router(model, 8781)).await;
                match res {
                    Ok(Ok(name)) => {
                        gemma_state.set(GemmaState::Active(name.clone()));
                        status_line.set(format!("● Gemma 1B activo ({name}) + Graph-RAG listo"));
                    }
                    Ok(Err(e)) => {
                        gemma_state.set(GemmaState::Error(e.to_string()));
                        status_line.set(format!("⚠ Error Gemma: {e}"));
                    }
                    Err(e) => {
                        gemma_state.set(GemmaState::Error(e.to_string()));
                    }
                }
            });
        }
    };

    // Toggle live microphone Whisper Metal STT
    let toggle_mic = {
        let sess = session.clone();
        move || {
            if listening.get() {
                let _ = sess.stop_listening();
                listening.set(false);
                status_line.set("🎙 Micrófono detenido".to_owned());
                return;
            }
            let model = home_dir()
                .join(".kerygmaflow/models/ggml-base.bin")
                .to_string_lossy()
                .into_owned();
            match sess.start_listening(model) {
                Ok(()) => {
                    listening.set(true);
                    status_line.set("🎙 Escuchando en vivo (Whisper Metal + Graph-RAG)...".to_owned());
                }
                Err(e) => {
                    status_line.set(format!("⚠ Error micrófono: {e}"));
                }
            }
        }
    };

    // Import PPTX / DOCX / MD / TXT via native OS file picker
    let import_doc = {
        let sess = session.clone();
        move || {
            let sess_bg = sess.clone();
            spawn(async move {
                let picked = pick_paths(OpenDialog::default()).await;
                let Ok(Some(paths)) = picked else {
                    return;
                };
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                let path_str = path.to_string_lossy().into_owned();
                status_line.set(format!("📂 Importando {} (OCR si es NotebookLM)...", path_str));
                let sess_run = sess_bg.clone();
                let res = blocking(move || sess_run.import_sermon_document(path_str, now_ms())).await;
                match res {
                    Ok(Ok(_trace)) => {
                        let sc = sess_bg.get_scenes().unwrap_or_default();
                        let count = sc.len();
                        let first_title = sc
                            .first()
                            .map(|s| s.title.clone())
                            .unwrap_or_else(|| "Presentación".to_owned());
                        scenes.set(sc);
                        active_scene_idx.set(0);
                        projected.set(None);
                        scope_size.set(sess_bg.sermon_scope_size());
                        status_line.set(format!(
                            "✓ Cargado «{}» ({} escenas · subgrafo CSR: {} versículos)",
                            first_title,
                            count,
                            sess_bg.sermon_scope_size()
                        ));
                    }
                    Ok(Err(e)) => {
                        status_line.set(format!("⚠ Error al importar: {e}"));
                    }
                    Err(e) => {
                        status_line.set(format!("⚠ Error tarea importación: {e}"));
                    }
                }
            });
        }
    };

    // Explicit 2-stage Graph-RAG semantic inference button ("🧠 Inferir")
    let run_infer = {
        let sess = session.clone();
        let apply = apply_deltas.clone();
        move || {
            let q = query.get().trim().to_owned();
            if q.is_empty() {
                status_line.set("Escribe una frase o cita para inferir con Graph-RAG".to_owned());
                return;
            }
            status_line.set(format!("🧠 Graph-RAG analizando «{q}»..."));
            let sess_bg = sess.clone();
            let apply_after = apply.clone();
            spawn(async move {
                let started = std::time::Instant::now();
                let res = blocking(move || sess_bg.infer_semantic_query(q, now_ms())).await;
                let ms = started.elapsed().as_millis();
                match res {
                    Ok(Ok(tr)) => {
                        if tr.deltas.is_empty() {
                            status_line.set(format!(
                                "Sin coincidencia clara ({ms} ms). Activa Gemma 1B para paráfrasis."
                            ));
                        } else {
                            apply_after(&tr.deltas);
                            status_line.set(format!(
                                "🧠 Graph-RAG → {:?} en {} ms",
                                tr.reason, ms
                            ));
                        }
                    }
                    Ok(Err(e)) => status_line.set(format!("⚠ Error inferencia: {e}")),
                    Err(e) => status_line.set(format!("⚠ Error tarea: {e}")),
                }
            });
        }
    };

    // Cycle Bible version (RVR1960 default)
    let cycle_version = {
        let sess = session.clone();
        move || {
            let list = versions.get();
            if list.len() <= 1 {
                return;
            }
            let cur = active_version.get();
            let idx = list.iter().position(|v| v == &cur).unwrap_or(0);
            let next = list[(idx + 1) % list.len()].clone();
            if let Ok(switched) = sess.switch_bible_version(next) {
                active_version.set(switched.clone());
                status_line.set(format!("📖 Versión activa: {switched}"));
            }
        }
    };

    // Toggle Wi-Fi WebSocket /stage server
    let toggle_ws = {
        let sess = session.clone();
        move || {
            if ws_url.get().is_some() {
                let _ = sess.stop_stage_server();
                ws_url.set(None);
                status_line.set("📡 Servidor /stage detenido".to_owned());
            } else {
                match sess.start_stage_server(8787) {
                    Ok(info) => {
                        let url = info.url.clone();
                        ws_url.set(Some(url.clone()));
                        status_line.set(format!("📡 WebSocket /stage activo en {url}"));
                    }
                    Err(e) => status_line.set(format!("⚠ Error WebSocket: {e}")),
                }
            }
        }
    };

    let sess_main = session.clone();
    let img_cache_main = img_cache.clone();
    let main_content = move || {
        let sess_pick = sess_main.clone();
        let sess_scene = sess_main.clone();
        let sess_nav = sess_main.clone();
        let sess_tpl = sess_main.clone();
        let cache_stage = img_cache_main.clone();
        let cache_preview = img_cache_main.clone();
        let run_search_cb = run_search.clone();
        let toggle_gemma_cb = toggle_gemma.clone();
        let toggle_mic_cb = toggle_mic.clone();
        let import_doc_cb = import_doc.clone();
        let run_infer_cb = run_infer.clone();
        let run_infer_submit = run_infer.clone();
        let cycle_ver_cb = cycle_version.clone();
        let toggle_ws_cb = toggle_ws.clone();
        let apply_nav = apply_deltas.clone();

        // Automatically target external display (HDMI/USB-C projector) if one is connected
        let stage_window = {
            let mut win = app_window()
                .id("stage")
                .title(move || {
                    if tablet_emulation.get() {
                        "KerygmaFlow — Emulación Tablet (1024×768)".to_owned()
                    } else {
                        "KerygmaFlow — Proyector Stage (16:9)".to_owned()
                    }
                })
                .default_size(if tablet_emulation.get() {
                    size(px(1024.0), px(768.0))
                } else {
                    size(px(1120.0), px(630.0))
                })
                .open(stage_open)
                .on_open_change(move |ev| stage_open.set(ev.open))
                .content(move || {
                    render_stage_surface(
                        projected,
                        scenes,
                        active_scene_idx,
                        template,
                        blackout,
                        cache_stage.clone(),
                        false,
                    )
                });
            let all_displays = displays();
            if !tablet_emulation.get() && all_displays.len() > 1 {
                win = win
                    .display(all_displays[1].id)
                    .default_mode(WindowMode::FullScreen);
            }
            win
        };

        view()
            .flex_1()
            .flex_col()
            .bg(color_from_rgb(0x0D1117))
            .text_color(color_from_rgb(0xE6EDF3))
            .p(px(14.0))
            .gap(px(10.0))
            .child(stage_window)
            // Row 1: Header & Primary Action Pills
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        view()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                text("KerygmaFlow · Native Shell")
                                    .text_size(px(16.0))
                                    .text_color(color_from_rgb(0xF8FAFC)),
                            )
                            .child(
                                text(move || {
                                    let n_disp = displays().len();
                                    let sc = scope_size.get();
                                    format!(
                                        "{} pantalla(s) · Subgrafo CSR: {} vers. · {}",
                                        n_disp,
                                        sc,
                                        ws_url
                                            .get()
                                            .map(|u| format!("Web: {u}"))
                                            .unwrap_or_else(|| "Web: OFF".to_owned())
                                    )
                                })
                                .text_size(px(11.0))
                                .text_color(color_from_rgb(0x94A3B8)),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            // Import PPTX / DOCX / MD
                            .child(action_pill("📂 Importar", 0x1E293B, import_doc_cb))
                            // Bible version selector
                            .child(
                                view()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(color_from_rgb(0x1E293B))
                                    .on_press(cycle_ver_cb)
                                    .child(
                                        text(move || format!("📖 {}", active_version.get()))
                                            .text_size(px(12.0))
                                            .text_color(color_from_rgb(0xF8FAFC)),
                                    ),
                            )
                            // Whisper Mic toggle
                            .child(
                                view()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(move || {
                                        if listening.get() {
                                            color_from_rgb(0xDC2626)
                                        } else {
                                            color_from_rgb(0x1E293B)
                                        }
                                    })
                                    .on_press(toggle_mic_cb)
                                    .child(
                                        text(move || {
                                            if listening.get() {
                                                "⏹ Detener Voz"
                                            } else {
                                                "🎙 Escuchar"
                                            }
                                        })
                                        .text_size(px(12.0))
                                        .text_color(color_from_rgb(0xFFFFFF)),
                                    ),
                            )
                            // Gemma 1B status button
                            .child(
                                view()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(move || match gemma_state.get() {
                                        GemmaState::Active(_) => color_from_rgb(0x166534),
                                        GemmaState::Starting => color_from_rgb(0x854D0E),
                                        GemmaState::Error(_) => color_from_rgb(0x991B1B),
                                        GemmaState::Off => color_from_rgb(0x1E293B),
                                    })
                                    .on_press(toggle_gemma_cb)
                                    .child(
                                        text(move || match gemma_state.get() {
                                            GemmaState::Active(_) => "● Gemma ACTIVO".to_owned(),
                                            GemmaState::Starting => "◌ Iniciando...".to_owned(),
                                            GemmaState::Error(_) => "⚠ Gemma Error".to_owned(),
                                            GemmaState::Off => "○ Gemma 1B".to_owned(),
                                        })
                                        .text_size(px(12.0))
                                        .text_color(color_from_rgb(0xF8FAFC)),
                                    ),
                            )
                            // WebSocket /stage toggle
                            .child(
                                view()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(move || {
                                        if ws_url.get().is_some() {
                                            color_from_rgb(0x0F766E)
                                        } else {
                                            color_from_rgb(0x1E293B)
                                        }
                                    })
                                    .on_press(toggle_ws_cb)
                                    .child(
                                        text(move || {
                                            if ws_url.get().is_some() {
                                                "📡 /stage ON"
                                            } else {
                                                "📡 /stage OFF"
                                            }
                                        })
                                        .text_size(px(12.0))
                                        .text_color(color_from_rgb(0xFFFFFF)),
                                    ),
                            )
                            // Tablet emulation toggle
                            .child(
                                view()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(move || {
                                        if tablet_emulation.get() {
                                            color_from_rgb(0x7C3AED)
                                        } else {
                                            color_from_rgb(0x1E293B)
                                        }
                                    })
                                    .on_press(move || {
                                        tablet_emulation.update(|v| *v = !*v);
                                        stage_open.set(true);
                                    })
                                    .child(
                                        text(move || {
                                            if tablet_emulation.get() {
                                                "📱 Tablet ON"
                                            } else {
                                                "📱 Tablet"
                                            }
                                        })
                                        .text_size(px(12.0))
                                        .text_color(color_from_rgb(0xFFFFFF)),
                                    ),
                            )
                            // Stage window toggle
                            .child(
                                view()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(move || {
                                        if stage_open.get() {
                                            color_from_rgb(0x1D4ED8)
                                        } else {
                                            color_from_rgb(0x1E293B)
                                        }
                                    })
                                    .on_press(move || stage_open.update(|v| *v = !*v))
                                    .child(
                                        text(move || {
                                            if stage_open.get() {
                                                "🖥 Proyector"
                                            } else {
                                                "🖥 Abrir Stage"
                                            }
                                        })
                                        .text_size(px(12.0))
                                        .text_color(color_from_rgb(0xFFFFFF)),
                                    ),
                            ),
                    ),
            )
            // Row 2: Search + Graph-RAG Infer Bar
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        input()
                            .flex_1()
                            .px(px(12.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .bg(color_from_rgb(0x161B22))
                            .text_color(color_from_rgb(0xF8FAFC))
                            .placeholder("Buscar cita (ej. 1 Tes 5:23) o frase para Graph-RAG (ej. la palabra de Dios es viva y eficaz)...")
                            .value(query)
                            .on_change(move |txt: &str| {
                                query.set(txt.to_owned());
                                run_search_cb(txt);
                            })
                            .on_submit(move |txt: &str| {
                                query.set(txt.to_owned());
                                suggestions.set(Vec::new());
                                run_infer_submit();
                            }),
                    )
                    .child(action_pill("✕", 0x21262D, move || {
                        query.set(String::new());
                        suggestions.set(Vec::new());
                    }))
                    .child(action_pill("🧠 Inferir", 0x7C3AED, run_infer_cb)),
            )
            // Suggestions dropdown
            .child(dynamic(move || {
                let items = suggestions.get();
                let sess = sess_pick.clone();
                if items.is_empty() {
                    return view().into_element();
                }
                let mut list = view()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(8.0))
                    .rounded(px(8.0))
                    .bg(color_from_rgb(0x161B22));
                for sug in items {
                    let s_item = sess.clone();
                    let tag = if sug.in_sermon { "★ Sermón · " } else { "" };
                    let label = format!("{tag}{}", sug.reference_label);
                    let preview = sug.preview_text.clone();
                    let s_id = sug.start_id;
                    let e_id = sug.end_id;
                    list = list.child(
                        view()
                            .flex_col()
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(color_from_rgb(0x1F2937))
                            .on_press(move || {
                                if let Ok(tr) = s_item.project_passage_ids(s_id, e_id, now_ms()) {
                                    if let Ok(verses) = s_item.get_passage_verses(s_id, e_id) {
                                        let reference = format_passage_ref(&verses);
                                        status_line.set(format!("Proyectado: {reference}"));
                                        projected.set(Some(ProjectedPassage {
                                            reference,
                                            verses,
                                            translation: s_item.translation(),
                                            highlighted_words: Vec::new(),
                                        }));
                                        blackout.set(false);
                                    }
                                    let _ = tr;
                                }
                                suggestions.set(Vec::new());
                            })
                            .child(
                                text(label)
                                    .text_size(px(12.0))
                                    .text_color(color_from_rgb(0xF59E0B)),
                            )
                            .child(
                                text(preview)
                                    .text_size(px(11.0))
                                    .text_color(color_from_rgb(0xCBD5E1)),
                            ),
                    );
                }
                list.into_element()
            }))
            // Row 3: Main Split (Left: Scene Cue Rail | Right: Live Preview + Stage Controls)
            .child(
                view()
                    .flex_1()
                    .flex_row()
                    .gap(px(12.0))
                    // Left: Scene Cue Rail
                    .child(
                        view()
                            .w(px(270.0))
                            .flex_col()
                            .gap(px(6.0))
                            .p(px(10.0))
                            .rounded(px(10.0))
                            .bg(color_from_rgb(0x161B22))
                            .child(
                                text(move || format!("Guion de Escenas ({})", scenes.get().len()))
                                    .text_size(px(13.0))
                                    .text_color(color_from_rgb(0xF8FAFC)),
                            )
                            .child(
                                scroll().flex_1().child(dynamic(move || {
                                    let list = scenes.get();
                                    let cur = active_scene_idx.get();
                                    let sess = sess_scene.clone();
                                    let mut col = view().flex_col().gap(px(5.0));
                                    for sc in list {
                                        let is_cur = sc.index == cur;
                                        let s_jump = sess.clone();
                                        let id = sc.index;
                                        let title = format!("{}. {}", sc.index + 1, sc.title);
                                        let kind_badge = if sc.image_path.is_some() {
                                            "🖼 Slide"
                                        } else {
                                            "📝 Escena"
                                        };
                                        col = col.child(
                                            view()
                                                .flex_col()
                                                .px(px(9.0))
                                                .py(px(7.0))
                                                .rounded(px(7.0))
                                                .bg(if is_cur {
                                                    color_from_rgb(0x1D4ED8)
                                                } else {
                                                    color_from_rgb(0x1F2937)
                                                })
                                                .on_press(move || {
                                                    if let Ok(Some(_)) =
                                                        s_jump.manual_jump(id, now_ms())
                                                    {
                                                        active_scene_idx.set(id);
                                                        projected.set(None);
                                                        blackout.set(false);
                                                        status_line
                                                            .set(format!("Escena #{}", id + 1));
                                                    }
                                                })
                                                .child(
                                                    text(title)
                                                        .text_size(px(12.0))
                                                        .text_color(color_from_rgb(0xF8FAFC)),
                                                )
                                                .child(
                                                    text(kind_badge)
                                                        .text_size(px(10.0))
                                                        .text_color(color_from_rgb(0x94A3B8)),
                                                ),
                                        );
                                    }
                                    col.into_element()
                                })),
                            ),
                    )
                    // Right: Live Preview + Navigation & Templates
                    .child(
                        view()
                            .flex_1()
                            .flex_col()
                            .gap(px(8.0))
                            // Navigation & Stage control strip
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child({
                                        let s = sess_nav.clone();
                                        action_pill("◀ Anterior", 0x1E293B, move || {
                                            let cur = active_scene_idx.get();
                                            if cur > 0 {
                                                let target = cur - 1;
                                                if s.manual_jump(target, now_ms()).is_ok() {
                                                    active_scene_idx.set(target);
                                                    projected.set(None);
                                                    blackout.set(false);
                                                }
                                            }
                                        })
                                    })
                                    .child({
                                        let s = sess_nav.clone();
                                        action_pill("Siguiente ▶", 0x1E293B, move || {
                                            let target = active_scene_idx.get() + 1;
                                            if (target as usize) < scenes.get().len()
                                                && s.manual_jump(target, now_ms()).is_ok()
                                            {
                                                active_scene_idx.set(target);
                                                projected.set(None);
                                                blackout.set(false);
                                            }
                                        })
                                    })
                                    .child({
                                        let s = sess_nav.clone();
                                        action_pill("↩ Volver a Slide", 0x334155, move || {
                                            let _ = s.clear_overlay(now_ms());
                                            projected.set(None);
                                            blackout.set(false);
                                        })
                                    })
                                    .child({
                                        let s = sess_nav.clone();
                                        let ap = apply_nav.clone();
                                        action_pill("↶ Undo", 0x334155, move || {
                                            if let Ok(Some(tr)) = s.undo(now_ms()) {
                                                ap(&tr.deltas);
                                            }
                                        })
                                    })
                                    .child({
                                        let s = sess_nav.clone();
                                        view()
                                            .px(px(10.0))
                                            .py(px(6.0))
                                            .rounded(px(7.0))
                                            .bg(move || {
                                                if frozen.get() {
                                                    color_from_rgb(0x0284C7)
                                                } else {
                                                    color_from_rgb(0x1E293B)
                                                }
                                            })
                                            .on_press(move || {
                                                let next = !frozen.get();
                                                let _ = s.set_freeze(next, now_ms());
                                                frozen.set(next);
                                            })
                                            .child(
                                                text(move || {
                                                    if frozen.get() { "❄ Frozen" } else { "❄ Freeze" }
                                                })
                                                .text_size(px(12.0))
                                                .text_color(color_from_rgb(0xFFFFFF)),
                                            )
                                    })
                                    .child(
                                        view()
                                            .px(px(10.0))
                                            .py(px(6.0))
                                            .rounded(px(7.0))
                                            .bg(move || {
                                                if blackout.get() {
                                                    color_from_rgb(0xDC2626)
                                                } else {
                                                    color_from_rgb(0x334155)
                                                }
                                            })
                                            .on_press(move || blackout.update(|b| *b = !*b))
                                            .child(
                                                text(move || {
                                                    if blackout.get() {
                                                        "Quitar Blackout"
                                                    } else {
                                                        "Blackout"
                                                    }
                                                })
                                                .text_size(px(12.0))
                                                .text_color(color_from_rgb(0xFFFFFF)),
                                            ),
                                    ),
                            )
                            // Live Preview 16:9
                            .child(
                                view()
                                    .flex_1()
                                    .rounded(px(10.0))
                                    .overflow_hidden()
                                    .child(render_stage_surface(
                                        projected,
                                        scenes,
                                        active_scene_idx,
                                        template,
                                        blackout,
                                        cache_preview.clone(),
                                        true,
                                    )),
                            )
                            // Template selector strip
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(template_pill(
                                        FfiTemplateId::CinematicStory,
                                        template,
                                        sess_tpl.clone(),
                                    ))
                                    .child(template_pill(
                                        FfiTemplateId::ExpositoryEditorial,
                                        template,
                                        sess_tpl.clone(),
                                    ))
                                    .child(template_pill(
                                        FfiTemplateId::PureMinimal,
                                        template,
                                        sess_tpl.clone(),
                                    ))
                                    .child(template_pill(
                                        FfiTemplateId::HighContrastStage,
                                        template,
                                        sess_tpl.clone(),
                                    )),
                            ),
                    ),
            )
            // Row 4: Live Transcript + Observability Footer
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        text(move || status_line.get())
                            .text_size(px(11.0))
                            .text_color(color_from_rgb(0x94A3B8)),
                    )
                    .child(
                        text(move || {
                            let tr = live_transcript.get();
                            if tr.is_empty() {
                                String::new()
                            } else {
                                format!("🎙 «{tr}»")
                            }
                        })
                        .text_size(px(11.0))
                        .text_color(color_from_rgb(0x38BDF8)),
                    ),
            )
    };

    app_window()
        .id("main")
        .title("KerygmaFlow — Assistant (Native nsh)")
        .default_size(size(px(1120.0), px(720.0)))
        .content(main_content)
}

fn action_pill(label: &'static str, bg_hex: u32, on_click: impl Fn() + 'static) -> impl IntoElement {
    view()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .bg(color_from_rgb(bg_hex))
        .on_press(on_click)
        .child(
            text(label)
                .text_size(px(12.0))
                .text_color(color_from_rgb(0xF8FAFC)),
        )
}

fn template_pill(
    kind: FfiTemplateId,
    active: Signal<FfiTemplateId>,
    sess: Arc<KerygmaSession>,
) -> impl IntoElement {
    view()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if active.get() == kind {
                color_from_rgb(0xF59E0B)
            } else {
                color_from_rgb(0x1E293B)
            }
        })
        .on_press(move || {
            active.set(kind);
            let _ = sess.update_theme(default_theme_for_template(kind), now_ms());
        })
        .child(
            text(template_label(kind))
                .text_size(px(12.0))
                .text_color(move || {
                    if active.get() == kind {
                        color_from_rgb(0x0B0E14)
                    } else {
                        color_from_rgb(0xE2E8F0)
                    }
                }),
        )
}
