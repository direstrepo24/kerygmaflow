//! KerygmaFlow Native Desktop App powered by `nsh` (Native Shell).
//!
//! Stable Release (`main`): 0% JVM · 0% UniFFI · 0% WebView · 0% LLM required.
//! - Instant two-tier Bible search (PPTX/DOCX/PDF sermon priority on top + full 31,103-verse RVR1960 below)
//! - Imports PPTX (Microsoft PowerPoint, Google Slides, NotebookLM image decks), PDF, DOCX, MD, TXT
//! - Scene Cue Rail with automatic Scripture/Image/Text slide projection
//! - Deterministic Spanish voice commands & biblical connectors (Whisper Metal STT, 0 LLM)
//! - Live Font Size control (`A-` / `A+`) in the bottom-left corner, synced to Stage & WebSocket `/stage`
//! - Dual native windows (`Assistant` + `Stage 16:9`) + automatic HDMI projector + Tablet mode + WebSocket `/stage`.

mod lexicon;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kf_ffi::{
    FfiSceneSummary, FfiStageDelta, FfiStageServerInfo, FfiTemplateId, FfiThemeConfig, FfiVerse,
    FfiVerseSuggestion, KerygmaSession, default_theme_for_template,
};
use lexicon::{
    InterlinearToken, OriginalWordEntry, fetch_interlinear_verse, logosklogos_url,
    lookup_strong_definition,
};
#[cfg(not(target_os = "ios"))]
use nsh_core::desktop::WindowMode;
#[cfg(not(target_os = "ios"))]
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

/// Renders a crisp RGBA bitmap (with 2-module white quiet zone) from `FfiStageServerInfo` QR matrix.
fn build_qr_rgba(info: &FfiStageServerInfo, scale: u32) -> Option<ImageSrc> {
    let n = info.qr_size;
    if n == 0 || info.qr_modules.len() < (n * n) as usize {
        return None;
    }
    let quiet = 2u32;
    let total_mods = n + quiet * 2;
    let dim = total_mods * scale;
    let mut pixels = vec![255u8; (dim * dim * 4) as usize];

    for my in 0..n {
        for mx in 0..n {
            if info.qr_modules[(my * n + mx) as usize] {
                let x0 = (mx + quiet) * scale;
                let y0 = (my + quiet) * scale;
                for dy in 0..scale {
                    for dx in 0..scale {
                        let idx = (((y0 + dy) * dim + (x0 + dx)) * 4) as usize;
                        pixels[idx] = 11;
                        pixels[idx + 1] = 14;
                        pixels[idx + 2] = 20;
                        pixels[idx + 3] = 255;
                    }
                }
            }
        }
    }
    Some(ImageSrc::rgba(dim, dim, pixels))
}

#[derive(Clone, Debug, PartialEq)]
struct ProjectedPassage {
    reference: String,
    verses: Vec<FfiVerse>,
    translation: String,
    highlighted_words: Vec<u16>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

/// Resolves `RVR1960.kfb` in portable order:
/// 1. On iOS: writable `Documents/kerygmaflow/RVR1960.kfb` (auto-copying bundled `.kfb` if present).
/// 2. Next to the executable (`./bibles/RVR1960.kfb`) — zero-setup portable Windows/macOS ZIP!
/// 3. User data directory (`~/.kerygmaflow/bibles/RVR1960.kfb` or `%USERPROFILE%\.kerygmaflow\bibles\RVR1960.kfb`).
fn resolve_default_kfb_path() -> PathBuf {
    #[cfg(target_os = "ios")]
    {
        let docs_dir = home_dir().join("Documents").join("kerygmaflow");
        let _ = std::fs::create_dir_all(&docs_dir);
        let target = docs_dir.join("RVR1960.kfb");
        if !target.exists() {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    for cand in [
                        dir.join("RVR1960.kfb"),
                        dir.join("bibles").join("RVR1960.kfb"),
                    ] {
                        if cand.exists() {
                            let _ = std::fs::copy(&cand, &target);
                            break;
                        }
                    }
                }
            }
        }
        return target;
    }

    #[cfg(not(target_os = "ios"))]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let portable = dir.join("bibles").join("RVR1960.kfb");
                if portable.exists() {
                    return portable;
                }
            }
        }
        home_dir().join(".kerygmaflow").join("bibles").join("RVR1960.kfb")
    }
}

/// Resolves the best installed Whisper STT model in priority order:
/// `ggml-large-v3-turbo-q5_0.bin` -> `ggml-large-v3-turbo.bin` -> `ggml-small.bin` -> `ggml-base.bin`
/// checking portable `./models/` next to the executable first, then `~/.kerygmaflow/models/`.
fn resolve_default_whisper_path() -> PathBuf {
    const CANDIDATES: &[&str] = &[
        "ggml-large-v3-turbo-q5_0.bin",
        "ggml-large-v3-turbo.bin",
        "ggml-small.bin",
        "ggml-base.bin",
    ];
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("models"));
        }
    }
    let user_models = home_dir().join(".kerygmaflow").join("models");
    dirs.push(user_models.clone());

    for name in CANDIDATES {
        for dir in &dirs {
            let candidate = dir.join(name);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    user_models.join("ggml-base.bin")
}

fn resolve_default_gemma_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let portable = dir.join("models").join("gemma-3-1b-it-Q4_K_M.gguf");
            if portable.exists() {
                return portable;
            }
        }
    }
    home_dir()
        .join(".kerygmaflow")
        .join("models")
        .join("gemma-3-1b-it-Q4_K_M.gguf")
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
#[derive(Clone, Debug, PartialEq)]
struct SelectedOriginalStudy {
    spanish: String,
    entry: OriginalWordEntry,
    morph: Option<String>,
}

fn render_stage_surface(
    projected: Signal<Option<ProjectedPassage>>,
    selected_study: Signal<Option<SelectedOriginalStudy>>,
    project_original: Signal<bool>,
    scenes: Signal<Vec<FfiSceneSummary>>,
    active_scene_idx: Signal<u32>,
    template: Signal<FfiTemplateId>,
    font_scale: Signal<f32>,
    blackout: Signal<bool>,
    img_cache: RgbaSlideCache,
    is_preview: bool,
) -> impl IntoElement {
    let base_text_size = if is_preview { 16.0 } else { 42.0 };
    let ref_text_size = if is_preview { 12.0 } else { 22.0 };
    let title_text_size = if is_preview { 18.0 } else { 46.0 };
    let sub_text_size = if is_preview { 12.0 } else { 24.0 };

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

            let scale = font_scale.get().clamp(0.6, 2.0);
            let (_, fg, accent) = template_palette(template.get());

            // Priority 1: Active Scripture Passage (either manual search or Passage slide)
            if let Some(p) = projected.get() {
                let combined: String = p
                    .verses
                    .iter()
                    .map(|v| v.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                let mut col = view()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .p(px(if is_preview { 18.0 } else { 64.0 }))
                    .gap(px(if is_preview { 8.0 } else { 24.0 }))
                    .child(
                        text(format!("«{combined}»"))
                            .text_size(px(base_text_size * scale))
                            .text_color(color_from_rgb(fg)),
                    )
                    .child(
                        text(format!("— {} ({})", p.reference, p.translation))
                            .text_size(px(ref_text_size * scale))
                            .text_color(color_from_rgb(accent)),
                    );

                if project_original.get() {
                    if let Some(study) = selected_study.get() {
                        let e = &study.entry;
                        col = col.child(
                            view()
                                .flex_col()
                                .items_center()
                                .px(px(if is_preview { 12.0 } else { 28.0 }))
                                .py(px(if is_preview { 6.0 } else { 14.0 }))
                                .rounded(px(10.0))
                                .bg(color_from_rgb(0x1E293B))
                                .gap(px(4.0))
                                .child(
                                    text(if study.spanish != e.original && !study.spanish.is_empty() {
                                        format!(
                                            "«{}»  →  {}  ({}) [{}]",
                                            study.spanish, e.original, e.transliteration, e.strong
                                        )
                                    } else {
                                        format!(
                                            "{} · {} ({}) [{}]",
                                            e.language, e.original, e.transliteration, e.strong
                                        )
                                    })
                                    .text_size(px(if is_preview { 12.0 } else { 26.0 } * scale))
                                    .text_color(color_from_rgb(accent)),
                                )
                                .child(
                                    text(e.meaning.clone())
                                        .text_size(px(if is_preview { 10.0 } else { 18.0 } * scale))
                                        .text_color(color_from_rgb(0xE2E8F0)),
                                ),
                        );
                    }
                }
                return col.into_element();
            }

            // Priority 2: Active Scene (ImageAsset slide from PPTX/PDF or Text slide)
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
                let sub_text = if scene.subtitle.trim() == scene.title.trim() {
                    String::new()
                } else {
                    scene.subtitle.clone()
                };
                return view()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .p(px(if is_preview { 18.0 } else { 64.0 }))
                    .gap(px(if is_preview { 8.0 } else { 20.0 }))
                    .child(
                        text(scene.title.clone())
                            .text_size(px(title_text_size * scale))
                            .text_color(color_from_rgb(fg)),
                    )
                    .child(
                        text(sub_text)
                            .text_size(px(sub_text_size * scale))
                            .text_color(color_from_rgb(accent)),
                    )
                    .into_element();
            }

            view()
                .flex_1()
                .items_center()
                .justify_center()
                .child(
                    text("KerygmaFlow Stage")
                        .text_size(px(if is_preview { 16.0 } else { 36.0 }))
                        .text_color(color_from_rgb(fg)),
                )
                .into_element()
        }))
}

#[component]
pub fn App() -> impl IntoElement {
    let kfb_path = resolve_default_kfb_path();
    let session = KerygmaSession::new_demo(kfb_path.to_string_lossy().into_owned(), 700)
        .expect("Failed to initialize KerygmaSession");

    // Auto-start Wi-Fi WebSocket /stage server on port 8787 so tablets/projectors can connect right away
    let initial_ws_info = session.start_stage_server(8787).ok();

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
    let interlinear_tokens = signal(Vec::<InterlinearToken>::new());
    let interlinear_loading = signal(false);
    let selected_study = signal(Option::<SelectedOriginalStudy>::None);
    let project_original = signal(false);
    let interlinear_cache_dir = if cfg!(target_os = "ios") {
        home_dir()
            .join("Documents")
            .join("kerygmaflow")
            .join("interlinear")
    } else {
        home_dir().join(".kerygmaflow").join("interlinear")
    };
    let img_cache: RgbaSlideCache = Arc::new(Mutex::new(HashMap::new()));

    // Automatically load full-verse Greek (SBLGNT) or Hebrew (WLCa) interlinear with Strong's
    // whenever the projected verse changes (permanently cached on disk for offline reuse).
    {
        let cache_dir = interlinear_cache_dir.clone();
        effect(move || {
            let cur = projected.get();
            selected_study.set(None);
            project_original.set(false);
            let Some(p) = cur else {
                interlinear_tokens.set(Vec::new());
                interlinear_loading.set(false);
                return;
            };
            let Some(first_v) = p.verses.first() else {
                interlinear_tokens.set(Vec::new());
                return;
            };
            let book = first_v.book_name.clone();
            let ch = first_v.chapter;
            let vs = first_v.verse;
            let dir = cache_dir.clone();
            interlinear_loading.set(true);
            interlinear_tokens.set(Vec::new());
            spawn(async move {
                let toks = blocking(move || fetch_interlinear_verse(&dir, &book, ch, vs))
                    .await
                    .unwrap_or_default();
                interlinear_tokens.set(toks);
                interlinear_loading.set(false);
            });
        });
    }

    // Sync Greek/Hebrew Strong's overlay to WebSocket `/stage` whenever toggled (iOS, macOS, Windows)
    {
        let sess_ws_strong = session.clone();
        effect(move || {
            let show = project_original.get();
            let study = selected_study.get();
            if show {
                if let Some(s) = study {
                    let e = &s.entry;
                    let _ = sess_ws_strong.set_original_study(
                        s.spanish,
                        e.original.clone(),
                        e.transliteration.clone(),
                        e.strong.clone(),
                        e.language.clone(),
                        e.meaning.clone(),
                    );
                    return;
                }
            }
            let _ = sess_ws_strong.clear_original_study();
        });
    }
    let template = signal(initial_theme.template_id);
    let font_scale = signal(initial_theme.font_scale.clamp(0.6, 2.0));
    let blackout = signal(false);
    let frozen = signal(false);
    let stage_open = signal(true);
    let tablet_emulation = signal(false);
    let listening = signal(false);
    let llm_active = signal(false);
    let notes_loaded = signal(0_u32);
    let scene_notes = signal(Vec::<String>::new());
    let live_transcript = signal(String::new());
    let versions = signal(initial_versions);
    let active_version = signal(initial_translation);
    let scope_size = signal(session.sermon_scope_size());
    let ws_info = signal(initial_ws_info);
    let qr_panel_open = signal(false);
    let status_line = signal(format!(
        "Listo · {} versículos RVR1960 · Motor determinístico (0% LLM)",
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

    // Helper: persist and broadcast theme (template + font_scale) to Stage & WebSocket /stage
    let sync_theme = {
        let sess = session.clone();
        move |tpl: FfiTemplateId, scale: f32| {
            let mut theme = default_theme_for_template(tpl);
            theme.font_scale = scale.clamp(0.6, 2.0);
            let _ = sess.update_theme(theme, now_ms());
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

    // Two-tier search helper: PPTX/DOCX/PDF sermon priority on top + full RVR1960 below
    let run_search = {
        let sess = session.clone();
        move |q: &str| {
            let trimmed = q.trim();
            if trimmed.is_empty() {
                suggestions.set(Vec::new());
                return;
            }
            if let Ok(found) = sess.suggest_verses(trimmed.to_owned(), 8) {
                suggestions.set(found);
            }
        }
    };

    // Deterministic Enter / "Buscar" action (exact citation, voice command, or Graph-RAG FST — 0 LLM)
    let run_project_query = {
        let sess = session.clone();
        let apply = apply_deltas.clone();
        move || {
            let q = query.get().trim().to_owned();
            if q.is_empty() {
                return;
            }
            let started = std::time::Instant::now();
            match sess.infer_semantic_query(q.clone(), now_ms()) {
                Ok(tr) if !tr.deltas.is_empty() => {
                    apply(&tr.deltas);
                    suggestions.set(Vec::new());
                    status_line.set(format!(
                        "✓ Proyectado ({:?}) en {} ms",
                        tr.reason,
                        started.elapsed().as_millis()
                    ));
                }
                _ => {
                    // Fallback: pick top suggestion from two-tier list if present
                    if let Ok(found) = sess.suggest_verses(q, 1) {
                        if let Some(top) = found.first() {
                            if let Ok(tr) =
                                sess.project_passage_ids(top.start_id, top.end_id, now_ms())
                            {
                                apply(&tr.deltas);
                                suggestions.set(Vec::new());
                                status_line.set(format!("✓ Proyectado: {}", top.reference_label));
                                return;
                            }
                        }
                    }
                    status_line.set("Sin coincidencia exacta — selecciona una sugerencia de la lista".to_owned());
                }
            }
        }
    };

    // Toggle live microphone Whisper Metal STT (deterministic commands + connectors, 0 LLM)
    let toggle_mic = {
        let sess = session.clone();
        move || {
            if listening.get() {
                let _ = sess.stop_listening();
                listening.set(false);
                status_line.set("🎙 Micrófono detenido".to_owned());
                return;
            }
            let model = resolve_default_whisper_path()
                .to_string_lossy()
                .into_owned();
            match sess.start_listening(model) {
                Ok(()) => {
                    listening.set(true);
                    status_line.set("🎙 Comandos de voz activos (siguiente, imagen, citas)".to_owned());
                }
                Err(e) => {
                    status_line.set(format!("⚠ Error micrófono: {e}"));
                }
            }
        }
    };

    // Import PPTX / PDF / DOCX / MD / TXT / Images (.png, .jpg, .webp) via native OS file picker
    let import_doc = {
        let sess = session.clone();
        let apply = apply_deltas.clone();
        move || {
            let sess_bg = sess.clone();
            let apply_after = apply.clone();
            spawn(async move {
                let mut dlg = OpenDialog::default();
                dlg.multiple = true;
                let picked = pick_paths(dlg).await;
                let Ok(Some(paths)) = picked else {
                    return;
                };
                if paths.is_empty() {
                    return;
                }
                let path_strs: Vec<String> = paths
                    .into_iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                status_line.set(format!("📂 Importando {} archivo(s)...", path_strs.len()));
                let sess_run = sess_bg.clone();
                let res =
                    blocking(move || sess_run.import_media_files(path_strs, now_ms())).await;
                match res {
                    Ok(Ok(trace)) => {
                        let sc = sess_bg.get_scenes().unwrap_or_default();
                        let count = sc.len();
                        let first_title = sc
                            .first()
                            .map(|s| s.title.clone())
                            .unwrap_or_else(|| "Presentación".to_owned());
                        scenes.set(sc);
                        scene_notes.set(Vec::new());
                        notes_loaded.set(0);
                        active_scene_idx.set(0);
                        projected.set(None);
                        apply_after(&trace.deltas);
                        scope_size.set(sess_bg.sermon_scope_size());
                        status_line.set(format!(
                            "✓ Cargado «{}» ({} diapositivas · {} versículos indexados)",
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

    // Append one or more image slides (.png/.jpg/.webp) to the current sermon without replacing PPTX/PDF
    let append_images = {
        let sess = session.clone();
        let apply = apply_deltas.clone();
        move || {
            let sess_bg = sess.clone();
            let apply_after = apply.clone();
            spawn(async move {
                let mut dlg = OpenDialog::default();
                dlg.multiple = true;
                let picked = pick_paths(dlg).await;
                let Ok(Some(paths)) = picked else {
                    return;
                };
                if paths.is_empty() {
                    return;
                }
                let path_strs: Vec<String> = paths
                    .into_iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                let added = path_strs.len();
                status_line.set(format!("🖼 Agregando {added} imagen(es)..."));
                let sess_run = sess_bg.clone();
                let res =
                    blocking(move || sess_run.append_image_files(path_strs, now_ms())).await;
                match res {
                    Ok(Ok(trace)) => {
                        let sc = sess_bg.get_scenes().unwrap_or_default();
                        let count = sc.len();
                        scenes.set(sc);
                        projected.set(None);
                        apply_after(&trace.deltas);
                        scope_size.set(sess_bg.sermon_scope_size());
                        status_line.set(format!("✓ +{added} imagen(es) agregada(s) ({count} total)"));
                    }
                    Ok(Err(e)) => {
                        status_line.set(format!("⚠ Error imagen: {e}"));
                    }
                    Err(e) => {
                        status_line.set(format!("⚠ Error tarea imagen: {e}"));
                    }
                }
            });
        }
    };

    // Load spoken sermon manuscript/notes (.docx/.md/.txt) WITHOUT replacing Keynote/PPTX slides
    let load_notes = {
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
                status_line.set("📝 Indexando notas del sermón...".to_owned());
                let sess_run = sess_bg.clone();
                let res = blocking(move || sess_run.load_sermon_notes(path_str)).await;
                match res {
                    Ok(Ok(count)) => {
                        notes_loaded.set(count);
                        scene_notes.set(sess_bg.get_scene_notes());
                        scope_size.set(sess_bg.sermon_scope_size());
                        status_line.set(format!(
                            "✓ Notas enlazadas ({count} párrafos · {} versículos indexados)",
                            sess_bg.sermon_scope_size()
                        ));
                    }
                    Ok(Err(e)) => status_line.set(format!("⚠ Error notas: {e}")),
                    Err(e) => status_line.set(format!("⚠ Error interno notas: {e}")),
                }
            });
        }
    };

    // Toggle local Gemma 3 1B Metal Copilot (calm, 4s dwell, manuscript-aware)
    let toggle_llm = {
        let sess = session.clone();
        move || {
            if llm_active.get() {
                let _ = sess.stop_llm_router();
                llm_active.set(false);
                status_line.set("🧠 Copiloto Gemma 3 detenido".to_owned());
                return;
            }
            let model = resolve_default_gemma_path().to_string_lossy().into_owned();
            status_line.set("🧠 Iniciando Gemma 3 1B (Metal)...".to_owned());
            let sess_bg = sess.clone();
            spawn(async move {
                let res = blocking(move || sess_bg.start_llm_router(model, 18081)).await;
                match res {
                    Ok(Ok(name)) => {
                        llm_active.set(true);
                        status_line.set(format!("🧠 Copiloto activo: {name} (modo sereno 4s)"));
                    }
                    Ok(Err(e)) => status_line.set(format!("⚠ Error Gemma 3: {e}")),
                    Err(e) => status_line.set(format!("⚠ Error interno Gemma 3: {e}")),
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
            if ws_info.get().is_some() {
                let _ = sess.stop_stage_server();
                ws_info.set(None);
                status_line.set("📡 Servidor WebSocket /stage detenido".to_owned());
            } else {
                match sess.start_stage_server(8787) {
                    Ok(info) => {
                        let url = info.url.clone();
                        ws_info.set(Some(info));
                        status_line.set(format!("📡 WebSocket /stage activo en {url}"));
                    }
                    Err(e) => status_line.set(format!("⚠ Error WebSocket: {e}")),
                }
            }
        }
    };

    #[cfg(target_os = "ios")]
    {
        let active_tab = signal(0_u8); // 0 = En Vivo, 1 = Biblia + Strong, 2 = Guion + AirDrop/Archivos
        let sess_nav = session.clone();
        let sess_pick = session.clone();
        let sess_scene = session.clone();
        let apply_nav = apply_deltas.clone();
        let apply_scene = apply_deltas.clone();
        let cache_preview = img_cache.clone();
        let run_search_cb = run_search.clone();
        let project_submit_cb = run_project_query.clone();
        let import_doc_cb = import_doc.clone();
        let append_img_cb = append_images.clone();
        let toggle_ws_cb = toggle_ws.clone();
        let sync_theme_tpl = sync_theme.clone();
        let interlinear_cache_ios = interlinear_cache_dir.clone();

        return view()
            .flex_1()
            .w_full()
            .h_full()
            .flex_col()
            .bg(color_from_rgb(0x0B0E14))
            .pt(px(52.0))
            .pb(px(22.0))
            .px(px(12.0))
            .gap(px(8.0))
            // Mobile Top Header
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        view()
                            .flex_col()
                            .child(
                                text("KerygmaFlow")
                                    .text_size(px(18.0))
                                    .text_color(color_from_rgb(0xF8FAFC)),
                            )
                            .child(
                                text(move || {
                                    let ver = active_version.get();
                                    let ws = ws_info
                                        .get()
                                        .map(|i| i.url)
                                        .unwrap_or_else(|| "Stage inactivo".to_owned());
                                    format!("{ver} · {ws}")
                                })
                                .text_size(px(10.0))
                                .text_color(color_from_rgb(0x94A3B8)),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                view()
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(move || {
                                        if qr_panel_open.get() {
                                            color_from_rgb(0x166534)
                                        } else if ws_info.get().is_some() {
                                            color_from_rgb(0x0F766E)
                                        } else {
                                            color_from_rgb(0x1E293B)
                                        }
                                    })
                                    .on_press(move || qr_panel_open.update(|v| *v = !*v))
                                    .child(
                                        text("📡 Stage QR")
                                            .text_size(px(12.0))
                                            .text_color(color_from_rgb(0xFFFFFF)),
                                    ),
                            ),
                    ),
            )
            // Collapsible Stage QR Card (iPhone → Church Projector PC/TV/iPad over Wi-Fi)
            .child(dynamic(move || {
                if !qr_panel_open.get() {
                    return view().into_element();
                }
                let toggle_ws_panel = toggle_ws_cb.clone();
                let mut card = view()
                    .w_full()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .p(px(10.0))
                    .rounded(px(10.0))
                    .bg(color_from_rgb(0x161B22));
                if let Some(info) = ws_info.get() {
                    let url_copy = info.url.clone();
                    if let Some(src) = build_qr_rgba(&info, 4) {
                        card = card.child(
                            view()
                                .w(px(140.0))
                                .h(px(140.0))
                                .rounded(px(8.0))
                                .overflow_hidden()
                                .bg(color_from_rgb(0xFFFFFF))
                                .child(
                                    image(src)
                                        .w(px(140.0))
                                        .h(px(140.0))
                                        .object_fit(ResizeMode::Contain),
                                ),
                        );
                    }
                    card = card
                        .child(
                            text(format!("📺 Proyector: {}", info.url))
                                .text_size(px(12.0))
                                .text_color(color_from_rgb(0x34D399)),
                        )
                        .child(
                            view()
                                .flex_row()
                                .gap(px(8.0))
                                .child(action_pill("📋 Copiar URL", 0x1D4ED8, move || {
                                    let _ = set_clipboard(url_copy.clone());
                                    status_line.set("✓ URL Stage copiada".to_owned());
                                }))
                                .child(action_pill("⏹ Apagar", 0x991B1B, toggle_ws_panel))
                                .child(action_pill("Cerrar", 0x334155, move || {
                                    qr_panel_open.set(false);
                                })),
                        );
                } else {
                    card = card
                        .child(
                            text("Activa Stage WebSocket para proyectar desde este iPhone por Wi-Fi")
                                .text_size(px(12.0))
                                .text_color(color_from_rgb(0x94A3B8)),
                        )
                        .child(action_pill("▶ Activar Stage (8787)", 0x0F766E, toggle_ws_panel));
                }
                card.into_element()
            }))
            // Main Tab Body
            .child(dynamic(move || {
                let tab = active_tab.get();
                match tab {
                    // TAB 0: EN VIVO (Preview + Big Thumb Controls + Templates)
                    0 => {
                        let s_prev = sess_nav.clone();
                        let ap_prev = apply_nav.clone();
                        let s_next = sess_nav.clone();
                        let ap_next = apply_nav.clone();
                        let s_clr = sess_nav.clone();
                        let s_frz = sess_nav.clone();
                        let sync_tpl = sync_theme_tpl.clone();
                        view()
                            .flex_1()
                            .w_full()
                            .min_h(px(0.0))
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                view()
                                    .flex_1()
                                    .min_h(px(180.0))
                                    .rounded(px(12.0))
                                    .overflow_hidden()
                                    .child(render_stage_surface(
                                        projected,
                                        selected_study,
                                        project_original,
                                        scenes,
                                        active_scene_idx,
                                        template,
                                        font_scale,
                                        blackout,
                                        cache_preview.clone(),
                                        true,
                                    )),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .gap(px(8.0))
                                    .child(
                                        view()
                                            .flex_1()
                                            .items_center()
                                            .py(px(14.0))
                                            .rounded(px(10.0))
                                            .bg(color_from_rgb(0x1D4ED8))
                                            .on_press(move || {
                                                let cur = active_scene_idx.get();
                                                if cur > 0 {
                                                    if let Ok(Some(tr)) =
                                                        s_prev.manual_jump(cur - 1, now_ms())
                                                    {
                                                        ap_prev(&tr.deltas);
                                                    }
                                                }
                                            })
                                            .child(
                                                text("◀ Anterior")
                                                    .text_size(px(15.0))
                                                    .text_color(color_from_rgb(0xFFFFFF)),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .flex_1()
                                            .items_center()
                                            .py(px(14.0))
                                            .rounded(px(10.0))
                                            .bg(color_from_rgb(0x1D4ED8))
                                            .on_press(move || {
                                                let target = active_scene_idx.get() + 1;
                                                if (target as usize) < scenes.get().len() {
                                                    if let Ok(Some(tr)) =
                                                        s_next.manual_jump(target, now_ms())
                                                    {
                                                        ap_next(&tr.deltas);
                                                    }
                                                }
                                            })
                                            .child(
                                                text("Siguiente ▶")
                                                    .text_size(px(15.0))
                                                    .text_color(color_from_rgb(0xFFFFFF)),
                                            ),
                                    ),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .gap(px(6.0))
                                    .child(
                                        view()
                                            .flex_1()
                                            .items_center()
                                            .py(px(10.0))
                                            .rounded(px(8.0))
                                            .bg(color_from_rgb(0x334155))
                                            .on_press(move || {
                                                let _ = s_clr.clear_overlay(now_ms());
                                                projected.set(None);
                                                status_line.set("↩ Volvió a diapositiva".to_owned());
                                            })
                                            .child(
                                                text("↩ Slide")
                                                    .text_size(px(13.0))
                                                    .text_color(color_from_rgb(0xFFFFFF)),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .flex_1()
                                            .items_center()
                                            .py(px(10.0))
                                            .rounded(px(8.0))
                                            .bg(move || {
                                                if frozen.get() {
                                                    color_from_rgb(0xD97706)
                                                } else {
                                                    color_from_rgb(0x0F766E)
                                                }
                                            })
                                            .on_press(move || {
                                                let next = !frozen.get();
                                                let _ = s_frz.set_freeze(next, now_ms());
                                                frozen.set(next);
                                            })
                                            .child(
                                                text(move || {
                                                    if frozen.get() { "❄ Frozen" } else { "❄ Freeze" }
                                                })
                                                .text_size(px(13.0))
                                                .text_color(color_from_rgb(0xFFFFFF)),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .flex_1()
                                            .items_center()
                                            .py(px(10.0))
                                            .rounded(px(8.0))
                                            .bg(move || {
                                                if blackout.get() {
                                                    color_from_rgb(0x991B1B)
                                                } else {
                                                    color_from_rgb(0x1E293B)
                                                }
                                            })
                                            .on_press(move || blackout.update(|b| *b = !*b))
                                            .child(
                                                text(move || {
                                                    if blackout.get() { "⬛ ON" } else { "⬛ Blackout" }
                                                })
                                                .text_size(px(13.0))
                                                .text_color(color_from_rgb(0xFFFFFF)),
                                            ),
                                    ),
                            )
                            .child(
                                scroll().horizontal().w_full().child(
                                    view()
                                        .flex_row()
                                        .gap(px(6.0))
                                        .child(template_pill(
                                            FfiTemplateId::CinematicStory,
                                            template,
                                            font_scale,
                                            sync_tpl.clone(),
                                        ))
                                        .child(template_pill(
                                            FfiTemplateId::ExpositoryEditorial,
                                            template,
                                            font_scale,
                                            sync_tpl.clone(),
                                        ))
                                        .child(template_pill(
                                            FfiTemplateId::PureMinimal,
                                            template,
                                            font_scale,
                                            sync_tpl.clone(),
                                        ))
                                        .child(template_pill(
                                            FfiTemplateId::HighContrastStage,
                                            template,
                                            font_scale,
                                            sync_tpl,
                                        )),
                                ),
                            )
                            .into_element()
                    }
                    // TAB 1: BIBLIA + INTERLINEAL ESPAÑOL -> GRIEGO/HEBREO STRONG
                    1 => {
                        let rs = run_search_cb.clone();
                        let ps = project_submit_cb.clone();
                        let sp = sess_pick.clone();
                        let ap = apply_deltas.clone();
                        let cache_dir_ios = interlinear_cache_ios.clone();

                        let mut sug_col = view().w_full().flex_col().gap(px(6.0));
                        for s in suggestions.get() {
                            let sid = s.start_id;
                            let eid = s.end_id;
                            let label = s.reference_label.clone();
                            let label_press = label.clone();
                            let prev = s.preview_text.clone();
                            let in_s = s.in_sermon;
                            let sess_c = sp.clone();
                            let ap_c = ap.clone();
                            sug_col = sug_col.child(
                                view()
                                    .w_full()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .p(px(10.0))
                                    .rounded(px(8.0))
                                    .bg(color_from_rgb(0x161B22))
                                    .on_press(move || {
                                        if let Ok(tr) = sess_c.project_passage_ids(sid, eid, now_ms()) {
                                            ap_c(&tr.deltas);
                                            suggestions.set(Vec::new());
                                            status_line.set(format!("✓ Proyectado: {label_press}"));
                                        }
                                    })
                                    .child(
                                        text(if in_s {
                                            format!("★ {label}")
                                        } else {
                                            label.clone()
                                        })
                                        .text_size(px(14.0))
                                        .text_color(color_from_rgb(0xF59E0B)),
                                    )
                                    .child(
                                        text(prev)
                                            .text_size(px(12.0))
                                            .text_color(color_from_rgb(0xCBD5E1)),
                                    ),
                            );
                        }

                        let mut inter_box = view().w_full().flex_col().gap(px(6.0));
                        if let Some(p) = projected.get() {
                            if let Some(fv) = p.verses.first() {
                                let url_btn = logosklogos_url(&fv.book_name, fv.chapter, fv.verse);
                                let toks = interlinear_tokens.get();
                                let mut chips = view().flex_row().gap(px(6.0));
                                for tok in &toks {
                                    let is_sel = selected_study.get().is_some_and(|s| {
                                        s.entry.strong == tok.strong && s.spanish == tok.spanish
                                    });
                                    let d = cache_dir_ios.clone();
                                    let sp_l = tok.spanish.clone();
                                    let sc = tok.strong.clone();
                                    let ow = tok.original.clone();
                                    let lg = tok.language.to_owned();
                                    let mp = tok.morph.clone();
                                    chips = chips.child(
                                        view()
                                            .flex_col()
                                            .items_center()
                                            .px(px(10.0))
                                            .py(px(6.0))
                                            .rounded(px(8.0))
                                            .bg(if is_sel {
                                                color_from_rgb(0xF59E0B)
                                            } else {
                                                color_from_rgb(0x1E3A5F)
                                            })
                                            .on_press(move || {
                                                let d2 = d.clone();
                                                let sp2 = sp_l.clone();
                                                let sc2 = sc.clone();
                                                let ow2 = ow.clone();
                                                let lg2 = lg.clone();
                                                let mp2 = mp.clone();
                                                spawn(async move {
                                                    if let Ok(e) = blocking(move || {
                                                        lookup_strong_definition(&d2, &sc2, &ow2, &lg2)
                                                    })
                                                    .await
                                                    {
                                                        selected_study.set(Some(
                                                            SelectedOriginalStudy {
                                                                spanish: sp2,
                                                                entry: e,
                                                                morph: mp2,
                                                            },
                                                        ));
                                                    }
                                                });
                                            })
                                            .child(
                                                text(tok.spanish.clone())
                                                    .text_size(px(13.0))
                                                    .text_color(if is_sel {
                                                        color_from_rgb(0x0B0E14)
                                                    } else {
                                                        color_from_rgb(0xF8FAFC)
                                                    }),
                                            )
                                            .child(
                                                text(format!("{} · {}", tok.original, tok.strong))
                                                    .text_size(px(10.0))
                                                    .text_color(if is_sel {
                                                        color_from_rgb(0x0B0E14)
                                                    } else {
                                                        color_from_rgb(0xFBBF24)
                                                    }),
                                            ),
                                    );
                                }

                                inter_box = inter_box
                                    .p(px(10.0))
                                    .rounded(px(10.0))
                                    .bg(color_from_rgb(0x161B22))
                                    .child(
                                        view()
                                            .w_full()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                text(format!("📖 {}", p.reference))
                                                    .text_size(px(13.0))
                                                    .text_color(color_from_rgb(0xF59E0B)),
                                            )
                                            .child(action_pill("🌐 LogosKLogos", 0x0F766E, move || {
                                                let _ = open_url(url_btn.clone());
                                            })),
                                    )
                                    .child(scroll().horizontal().w_full().child(chips));

                                if let Some(study) = selected_study.get() {
                                    let e = &study.entry;
                                    inter_box = inter_box.child(
                                        view()
                                            .w_full()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .p(px(10.0))
                                            .rounded(px(8.0))
                                            .bg(color_from_rgb(0x1E293B))
                                            .child(
                                                text(format!(
                                                    "«{}» → {} · {} [{}]",
                                                    study.spanish, e.original, e.transliteration, e.strong
                                                ))
                                                .text_size(px(14.0))
                                                .text_color(color_from_rgb(0xFBBF24)),
                                            )
                                            .child(
                                                text(e.meaning.clone())
                                                    .text_size(px(12.0))
                                                    .text_color(color_from_rgb(0xE2E8F0)),
                                            )
                                            .child(
                                                view()
                                                    .items_center()
                                                    .py(px(8.0))
                                                    .rounded(px(8.0))
                                                    .bg(if project_original.get() {
                                                        color_from_rgb(0x166534)
                                                    } else {
                                                        color_from_rgb(0x1D4ED8)
                                                    })
                                                    .on_press(move || {
                                                        project_original.update(|v| *v = !*v)
                                                    })
                                                    .child(
                                                        text(if project_original.get() {
                                                            "📺 Proyectando en Stage ●"
                                                        } else {
                                                            "📺 Proyectar debajo del versículo"
                                                        })
                                                        .text_size(px(12.0))
                                                        .text_color(color_from_rgb(0xFFFFFF)),
                                                    ),
                                            ),
                                    );
                                }
                            }
                        }

                        view()
                            .flex_1()
                            .w_full()
                            .min_h(px(0.0))
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                input()
                                    .w_full()
                                    .px(px(12.0))
                                    .py(px(10.0))
                                    .rounded(px(10.0))
                                    .bg(color_from_rgb(0x161B22))
                                    .text_color(color_from_rgb(0xF8FAFC))
                                    .placeholder("Buscar cita (Heb 11:1) o palabras...")
                                    .value(query)
                                    .on_change(move |txt: &str| {
                                        query.set(txt.to_owned());
                                        rs(txt);
                                    })
                                    .on_submit(move |_txt: &str| ps()),
                            )
                            .child(
                                scroll()
                                    .flex_1()
                                    .w_full()
                                    .child(view().w_full().flex_col().gap(px(8.0)).child(sug_col).child(inter_box)),
                            )
                            .into_element()
                    }
                    // TAB 2: GUION + IMPORTAR PPT / PDF / IMAGENES (AirDrop / Archivos)
                    _ => {
                        let imp = import_doc_cb.clone();
                        let app_img = append_img_cb.clone();
                        let mut list = view().w_full().flex_col().gap(px(6.0));
                        let active = active_scene_idx.get();
                        for sc in scenes.get() {
                            let idx = sc.index;
                            let is_act = idx == active;
                            let s_c = sess_scene.clone();
                            let ap_c = apply_scene.clone();
                            list = list.child(
                                view()
                                    .w_full()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .p(px(11.0))
                                    .rounded(px(8.0))
                                    .bg(if is_act {
                                        color_from_rgb(0x1D4ED8)
                                    } else {
                                        color_from_rgb(0x161B22)
                                    })
                                    .on_press(move || {
                                        if let Ok(Some(tr)) = s_c.manual_jump(idx, now_ms()) {
                                            ap_c(&tr.deltas);
                                            active_tab.set(0);
                                        }
                                    })
                                    .child(
                                        text(format!("{}. {}", idx + 1, sc.title))
                                            .text_size(px(14.0))
                                            .text_color(color_from_rgb(0xF8FAFC)),
                                    )
                                    .child(
                                        text(sc.subtitle)
                                            .text_size(px(11.0))
                                            .text_color(color_from_rgb(0xCBD5E1)),
                                    ),
                            );
                        }
                        view()
                            .flex_1()
                            .w_full()
                            .min_h(px(0.0))
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .gap(px(6.0))
                                    .child(
                                        view()
                                            .flex_1()
                                            .items_center()
                                            .py(px(12.0))
                                            .rounded(px(10.0))
                                            .bg(color_from_rgb(0x0F766E))
                                            .on_press(move || imp())
                                            .child(
                                                text("📥 PPT / PDF / Img")
                                                    .text_size(px(13.0))
                                                    .text_color(color_from_rgb(0xFFFFFF)),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .px(px(14.0))
                                            .items_center()
                                            .py(px(12.0))
                                            .rounded(px(10.0))
                                            .bg(color_from_rgb(0x1D4ED8))
                                            .on_press(move || app_img())
                                            .child(
                                                text("🖼 + Imagen")
                                                    .text_size(px(13.0))
                                                    .text_color(color_from_rgb(0xFFFFFF)),
                                            ),
                                    ),
                            )
                            .child(scroll().flex_1().w_full().child(list))
                            .into_element()
                    }
                }
            }))
            // Mobile Bottom Navigation Bar (3 Thumb Tabs)
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .gap(px(6.0))
                    .pt(px(4.0))
                    .child(mobile_tab_btn("📺 En Vivo", 0, active_tab))
                    .child(mobile_tab_btn("📖 Biblia", 1, active_tab))
                    .child(mobile_tab_btn("🎞 Guion", 2, active_tab)),
            )
            .into_element();
    }

    #[cfg(not(target_os = "ios"))]
    {
    let sess_main = session.clone();
    let img_cache_main = img_cache.clone();
    let main_content = move || {
        let sess_pick = sess_main.clone();
        let sess_scene = sess_main.clone();
        let sess_nav = sess_main.clone();
        let cache_stage = img_cache_main.clone();
        let cache_preview = img_cache_main.clone();
        let run_search_cb = run_search.clone();
        let toggle_mic_cb = toggle_mic.clone();
        let import_doc_cb = import_doc.clone();
        let append_img_cb = append_images.clone();
        let load_notes_cb = load_notes.clone();
        let toggle_llm_cb = toggle_llm.clone();
        let project_btn_cb = run_project_query.clone();
        let project_submit_cb = run_project_query.clone();
        let cycle_ver_cb = cycle_version.clone();
        let toggle_ws_cb = toggle_ws.clone();
        let apply_scene = apply_deltas.clone();
        let apply_nav = apply_deltas.clone();
        let sync_theme_tpl = sync_theme.clone();
        let sync_theme_minus = sync_theme.clone();
        let sync_theme_plus = sync_theme.clone();
        let interlinear_cache_dyn = interlinear_cache_dir.clone();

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
                        selected_study,
                        project_original,
                        scenes,
                        active_scene_idx,
                        template,
                        font_scale,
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
            // Row 1: Header & Primary Action Pills (Clean, no LLM clutter)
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
                                text("KerygmaFlow")
                                    .text_size(px(16.0))
                                    .text_color(color_from_rgb(0xF8FAFC)),
                            )
                            .child(
                                text(move || {
                                    let n_disp = displays().len();
                                    let sc = scope_size.get();
                                    format!(
                                        "{} pantalla(s) · Índice PPT: {} vers. · {}",
                                        n_disp,
                                        sc,
                                        ws_info
                                            .get()
                                            .map(|i| format!("Web: {}", i.url))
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
                            .child(action_pill("📂 PPT/Key/PDF", 0x1E293B, import_doc_cb))
                            .child(action_pill("🖼 + Img", 0x1D4ED8, append_img_cb))
                            .child(
                                view()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(move || {
                                        if notes_loaded.get() > 0 {
                                            color_from_rgb(0x0F766E)
                                        } else {
                                            color_from_rgb(0x1E293B)
                                        }
                                    })
                                    .on_press(load_notes_cb)
                                    .child(
                                        text(move || {
                                            let n = notes_loaded.get();
                                            if n > 0 {
                                                format!("📝 Notas ({n})")
                                            } else {
                                                "📝 Notas".to_owned()
                                            }
                                        })
                                        .text_size(px(12.0))
                                        .text_color(color_from_rgb(0xFFFFFF)),
                                    ),
                            )
                            .child(
                                view()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(move || {
                                        if llm_active.get() {
                                            color_from_rgb(0x7C3AED)
                                        } else {
                                            color_from_rgb(0x1E293B)
                                        }
                                    })
                                    .on_press(toggle_llm_cb)
                                    .child(
                                        text(move || {
                                            if llm_active.get() {
                                                "🧠 Gemma 3 ●"
                                            } else {
                                                "🧠 Copiloto IA"
                                            }
                                        })
                                        .text_size(px(12.0))
                                        .text_color(color_from_rgb(0xFFFFFF)),
                                    ),
                            )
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
                                                "🎙 Comandos Voz"
                                            }
                                        })
                                        .text_size(px(12.0))
                                        .text_color(color_from_rgb(0xFFFFFF)),
                                    ),
                            )
                            .child(
                                view()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(move || {
                                        if qr_panel_open.get() {
                                            color_from_rgb(0x0D9488)
                                        } else if ws_info.get().is_some() {
                                            color_from_rgb(0x0F766E)
                                        } else {
                                            color_from_rgb(0x1E293B)
                                        }
                                    })
                                    .on_press(move || qr_panel_open.update(|v| *v = !*v))
                                    .child(
                                        text(move || {
                                            if ws_info.get().is_some() {
                                                "📡 Stage QR ●"
                                            } else {
                                                "📡 Stage QR ○"
                                            }
                                        })
                                        .text_size(px(12.0))
                                        .text_color(color_from_rgb(0xFFFFFF)),
                                    ),
                            )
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
            // Optional Stage WebSocket QR Panel (toggle ON/OFF, scan QR, Copy URL, Open in Browser)
            .child(dynamic(move || {
                if !qr_panel_open.get() {
                    return view().into_element();
                }
                let toggle_ws_panel = toggle_ws_cb.clone();
                let cur_info = ws_info.get();

                let mut panel = view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(14.0))
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .bg(color_from_rgb(0x161B22));

                if let Some(info) = cur_info {
                    let url_copy = info.url.clone();
                    let url_open = info.url.clone();
                    let qr_src = build_qr_rgba(&info, 5);
                    if let Some(src) = qr_src {
                        panel = panel.child(
                            view()
                                .w(px(136.0))
                                .h(px(136.0))
                                .rounded(px(8.0))
                                .overflow_hidden()
                                .bg(color_from_rgb(0xFFFFFF))
                                .child(
                                    image(src)
                                        .w(px(136.0))
                                        .h(px(136.0))
                                        .object_fit(ResizeMode::Contain),
                                ),
                        );
                    }
                    let control_url = info.url.replace("/stage", "/control");
                    let control_copy = control_url.clone();
                    panel = panel.child(
                        view()
                            .flex_1()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                text("● Stage WebSocket ACTIVO (escanea el QR desde tablet, TV o navegador)")
                                    .text_size(px(13.0))
                                    .text_color(color_from_rgb(0x34D399)),
                            )
                            .child(
                                text(format!("📺 Proyector: {}", info.url))
                                    .text_size(px(13.0))
                                    .text_color(color_from_rgb(0xF8FAFC)),
                            )
                            .child(
                                text(format!("📱 Control Remoto Móvil: {control_url}"))
                                    .text_size(px(12.0))
                                    .text_color(color_from_rgb(0x38BDF8)),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(action_pill("📋 Copiar Stage", 0x1D4ED8, move || {
                                        let _ = set_clipboard(url_copy.clone());
                                        status_line.set(format!("✓ URL Stage copiada: {url_copy}"));
                                    }))
                                    .child(action_pill("📱 Copiar Control", 0x0369A1, move || {
                                        let _ = set_clipboard(control_copy.clone());
                                        status_line.set(format!("✓ URL Control copiada: {control_copy}"));
                                    }))
                                    .child(action_pill("🌐 Abrir Stage", 0x0F766E, move || {
                                        let _ = open_url(url_open.clone());
                                    }))
                                    .child(action_pill("⏹ Apagar", 0x991B1B, toggle_ws_panel))
                                    .child(action_pill("Cerrar", 0x334155, move || {
                                        qr_panel_open.set(false);
                                    })),
                            ),
                    );
                } else {
                    panel = panel.child(
                        view()
                            .flex_1()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                text("○ Stage WebSocket INACTIVO — actívalo para proyectar por Wi-Fi con QR")
                                    .text_size(px(13.0))
                                    .text_color(color_from_rgb(0x94A3B8)),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .gap(px(8.0))
                                    .child(action_pill("▶ Activar Stage (8787)", 0x0F766E, toggle_ws_panel))
                                    .child(action_pill("Cerrar", 0x334155, move || {
                                        qr_panel_open.set(false);
                                    })),
                            ),
                    );
                }

                panel.into_element()
            }))
            // Row 2: Instant Two-Tier Bible Search Bar (PPT priority + full RVR1960)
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
                            .placeholder("Buscar cita (Heb 11:1, 1 Tes 5:23) o palabras/temas (fe, certeza, viva eficaz)...")
                            .value(query)
                            .on_change(move |txt: &str| {
                                query.set(txt.to_owned());
                                run_search_cb(txt);
                            })
                            .on_submit(move |txt: &str| {
                                query.set(txt.to_owned());
                                project_submit_cb();
                            }),
                    )
                    .child(action_pill("✕", 0x21262D, move || {
                        query.set(String::new());
                        suggestions.set(Vec::new());
                    }))
                    .child(action_pill("Proyectar", 0x1D4ED8, project_btn_cb)),
            )
            // Suggestions dropdown (PPT matches first with ★ Sermón, then full RVR1960 below)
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
                                if let Ok(_tr) = s_item.project_passage_ids(s_id, e_id, now_ms()) {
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
                            .w(px(280.0))
                            .flex_col()
                            .gap(px(6.0))
                            .p(px(10.0))
                            .rounded(px(10.0))
                            .bg(color_from_rgb(0x161B22))
                            .child(
                                text(move || format!("Guion de Diapositivas ({})", scenes.get().len()))
                                    .text_size(px(13.0))
                                    .text_color(color_from_rgb(0xF8FAFC)),
                            )
                            .child(
                                scroll().flex_1().child(dynamic(move || {
                                    let list = scenes.get();
                                    let linked_notes = scene_notes.get();
                                    let cur = active_scene_idx.get();
                                    let sess = sess_scene.clone();
                                    let ap_sc = apply_scene.clone();
                                    let mut col = view().flex_col().gap(px(5.0));
                                    for sc in list {
                                        let is_cur = sc.index == cur;
                                        let s_jump = sess.clone();
                                        let ap_item = ap_sc.clone();
                                        let id = sc.index;
                                        let title = format!("{}. {}", sc.index + 1, sc.title);
                                        let kind_badge = if sc.image_path.is_some() {
                                            "🖼 Imagen".to_owned()
                                        } else if sc.media_kind == "passage" {
                                            format!("📖 {}", sc.subtitle)
                                        } else {
                                            "📝 Texto".to_owned()
                                        };
                                        let note_preview: Option<String> = linked_notes
                                            .get(id as usize)
                                            .filter(|n| !n.is_empty())
                                            .map(|n| {
                                                let s: String = n.chars().take(68).collect();
                                                format!("📝 {s}…")
                                            });
                                        let mut card = view()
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
                                                if let Ok(Some(tr)) =
                                                    s_jump.manual_jump(id, now_ms())
                                                {
                                                    ap_item(&tr.deltas);
                                                    status_line
                                                        .set(format!("Diapositiva #{}", id + 1));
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
                                            );
                                        if let Some(np) = note_preview {
                                            card = card.child(
                                                text(np)
                                                    .text_size(px(9.5))
                                                    .text_color(color_from_rgb(0x34D399)),
                                            );
                                        }
                                        col = col.child(card);
                                    }
                                    col.into_element()
                                })),
                            ),
                    )
                    // Right: Live Preview + Navigation & Templates
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .min_h(px(0.0))
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child({
                                        let s = sess_nav.clone();
                                        let ap = apply_nav.clone();
                                        action_pill("◀ Anterior", 0x1E293B, move || {
                                            let cur = active_scene_idx.get();
                                            if cur > 0 {
                                                let target = cur - 1;
                                                if let Ok(Some(tr)) = s.manual_jump(target, now_ms())
                                                {
                                                    ap(&tr.deltas);
                                                }
                                            }
                                        })
                                    })
                                    .child({
                                        let s = sess_nav.clone();
                                        let ap = apply_nav.clone();
                                        action_pill("Siguiente ▶", 0x1E293B, move || {
                                            let target = active_scene_idx.get() + 1;
                                            if (target as usize) < scenes.get().len() {
                                                if let Ok(Some(tr)) = s.manual_jump(target, now_ms())
                                                {
                                                    ap(&tr.deltas);
                                                }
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
                                    .min_h(px(180.0))
                                    .rounded(px(10.0))
                                    .overflow_hidden()
                                    .child(render_stage_surface(
                                        projected,
                                        selected_study,
                                        project_original,
                                        scenes,
                                        active_scene_idx,
                                        template,
                                        font_scale,
                                        blackout,
                                        cache_preview.clone(),
                                        true,
                                    )),
                            )
                            // Full-verse Interlinear Bar (ALL original Greek/Hebrew words + Strong's, 1 link only)
                            .child(dynamic(move || {
                                let Some(p) = projected.get() else {
                                    return view().into_element();
                                };
                                let Some(first_v) = p.verses.first() else {
                                    return view().into_element();
                                };
                                let book_name = first_v.book_name.clone();
                                let chapter = first_v.chapter;
                                let verse = first_v.verse;
                                let url_btn = logosklogos_url(&book_name, chapter, verse);
                                let toks = interlinear_tokens.get();
                                let loading = interlinear_loading.get();
                                let cache_dir_click = interlinear_cache_dyn.clone();

                                let mut chips = view().flex_row().items_center().gap(px(6.0));
                                if loading {
                                    chips = chips.child(
                                        text("Cargando texto original Griego/Hebreo...")
                                            .text_size(px(11.0))
                                            .text_color(color_from_rgb(0x94A3B8)),
                                    );
                                } else if toks.is_empty() {
                                    chips = chips.child(
                                        text("Sin conexión para descargar este capítulo (usa LogosKLogos o conéctate una vez para cachearlo offline).")
                                            .text_size(px(11.0))
                                            .text_color(color_from_rgb(0x94A3B8)),
                                    );
                                } else {
                                    for tok in &toks {
                                        let is_sel = selected_study.get().is_some_and(|s| {
                                            s.entry.strong == tok.strong
                                                && s.spanish == tok.spanish
                                        });
                                        let dir = cache_dir_click.clone();
                                        let sp_label = tok.spanish.clone();
                                        let strong_code = tok.strong.clone();
                                        let orig_word = tok.original.clone();
                                        let lang = tok.language.to_owned();
                                        let morph = tok.morph.clone();

                                        chips = chips.child(
                                            view()
                                                .flex_col()
                                                .items_center()
                                                .px(px(9.0))
                                                .py(px(4.0))
                                                .rounded(px(6.0))
                                                .bg(if is_sel {
                                                    color_from_rgb(0xF59E0B)
                                                } else {
                                                    color_from_rgb(0x1E3A5F)
                                                })
                                                .on_press(move || {
                                                    let d = dir.clone();
                                                    let sp = sp_label.clone();
                                                    let sc = strong_code.clone();
                                                    let ow = orig_word.clone();
                                                    let lg = lang.clone();
                                                    let mp = morph.clone();
                                                    spawn(async move {
                                                        let entry = blocking(move || {
                                                            lookup_strong_definition(&d, &sc, &ow, &lg)
                                                        })
                                                        .await;
                                                        if let Ok(e) = entry {
                                                            selected_study.set(Some(
                                                                SelectedOriginalStudy {
                                                                    spanish: sp,
                                                                    entry: e,
                                                                    morph: mp,
                                                                },
                                                            ));
                                                        }
                                                    });
                                                })
                                                .child(
                                                    text(tok.spanish.clone())
                                                        .text_size(px(13.0))
                                                        .text_color(if is_sel {
                                                            color_from_rgb(0x0B0E14)
                                                        } else {
                                                            color_from_rgb(0xF8FAFC)
                                                        }),
                                                )
                                                .child(
                                                    text(format!("{} · {}", tok.original, tok.strong))
                                                        .text_size(px(10.0))
                                                        .text_color(if is_sel {
                                                            color_from_rgb(0x0B0E14)
                                                        } else {
                                                            color_from_rgb(0xFBBF24)
                                                        }),
                                                ),
                                        );
                                    }
                                }

                                let header_label = if toks.first().map(|t| t.language) == Some("Hebreo") {
                                    "🔍 Palabras del versículo (clic en español → Hebreo + Strong):"
                                } else {
                                    "🔍 Palabras del versículo (clic en español → Griego + Strong):"
                                };

                                let mut box_col = view()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .flex_col()
                                    .gap(px(5.0))
                                    .p(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(color_from_rgb(0x161B22))
                                    .child(
                                        view()
                                            .w_full()
                                            .min_w(px(0.0))
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .child(
                                                text(header_label)
                                                    .text_size(px(11.0))
                                                    .text_color(color_from_rgb(0x94A3B8)),
                                            )
                                            .child(action_pill("🌐 LogosKLogos", 0x0F766E, move || {
                                                let _ = open_url(url_btn.clone());
                                            })),
                                    )
                                    .child(
                                        scroll()
                                            .horizontal()
                                            .w_full()
                                            .min_w(px(0.0))
                                            .child(chips),
                                    );

                                if let Some(study) = selected_study.get() {
                                    let e = &study.entry;
                                    let morph_tag = study
                                        .morph
                                        .as_ref()
                                        .map(|m| format!(" · {m}"))
                                        .unwrap_or_default();
                                    let title_str = if study.spanish != e.original
                                        && !study.spanish.is_empty()
                                    {
                                        format!(
                                            "«{}»  →  {}  ·  {} ({})  [{}]{}",
                                            study.spanish,
                                            e.original,
                                            e.transliteration,
                                            e.language,
                                            e.strong,
                                            morph_tag
                                        )
                                    } else {
                                        format!(
                                            "{}  ·  {} ({})  [{}]{}",
                                            e.original,
                                            e.transliteration,
                                            e.language,
                                            e.strong,
                                            morph_tag
                                        )
                                    };
                                    let left_info = view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            text(title_str)
                                                .text_size(px(15.0))
                                                .text_color(color_from_rgb(0xFBBF24)),
                                        )
                                        .child(
                                            text(e.meaning.clone())
                                                .text_size(px(11.0))
                                                .text_color(color_from_rgb(0xE2E8F0)),
                                        );

                                    let card = view()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(10.0))
                                        .px(px(10.0))
                                        .py(px(7.0))
                                        .rounded(px(7.0))
                                        .bg(color_from_rgb(0x1E293B))
                                        .child(left_info)
                                        .child(
                                            view()
                                                .px(px(10.0))
                                                .py(px(6.0))
                                                .rounded(px(6.0))
                                                .bg(if project_original.get() {
                                                    color_from_rgb(0x166534)
                                                } else {
                                                    color_from_rgb(0x1D4ED8)
                                                })
                                                .on_press(move || {
                                                    project_original.update(|v| *v = !*v)
                                                })
                                                .child(
                                                    text(if project_original.get() {
                                                        "📺 En Stage ●"
                                                    } else {
                                                        "📺 Proyectar"
                                                    })
                                                    .text_size(px(11.0))
                                                    .text_color(color_from_rgb(0xFFFFFF)),
                                                ),
                                        );
                                    box_col = box_col.child(card);
                                }

                                box_col.into_element()
                            }))
                            // Template selector strip
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(template_pill(
                                        FfiTemplateId::CinematicStory,
                                        template,
                                        font_scale,
                                        sync_theme_tpl.clone(),
                                    ))
                                    .child(template_pill(
                                        FfiTemplateId::ExpositoryEditorial,
                                        template,
                                        font_scale,
                                        sync_theme_tpl.clone(),
                                    ))
                                    .child(template_pill(
                                        FfiTemplateId::PureMinimal,
                                        template,
                                        font_scale,
                                        sync_theme_tpl.clone(),
                                    ))
                                    .child(template_pill(
                                        FfiTemplateId::HighContrastStage,
                                        template,
                                        font_scale,
                                        sync_theme_tpl.clone(),
                                    )),
                            ),
                    ),
            )
            // Row 4: Bottom Bar — Font Size (- / +) on the bottom-left + Status & Live Transcript
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    // Bottom-left: Font Size controls (A- / % / A+)
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(action_pill("A−", 0x1E293B, move || {
                                let next = (font_scale.get() - 0.1).clamp(0.6, 2.0);
                                font_scale.set(next);
                                sync_theme_minus(template.get(), next);
                                status_line.set(format!(
                                    "Tamaño de letra: {}%",
                                    (next * 100.0).round() as i32
                                ));
                            }))
                            .child(
                                text(move || {
                                    format!("Letra {}%", (font_scale.get() * 100.0).round() as i32)
                                })
                                .text_size(px(12.0))
                                .text_color(color_from_rgb(0xE2E8F0)),
                            )
                            .child(action_pill("A+", 0x1E293B, move || {
                                let next = (font_scale.get() + 0.1).clamp(0.6, 2.0);
                                font_scale.set(next);
                                sync_theme_plus(template.get(), next);
                                status_line.set(format!(
                                    "Tamaño de letra: {}%",
                                    (next * 100.0).round() as i32
                                ));
                            })),
                    )
                    // Center/Right: Status + Live Transcript
                    .child(
                        view()
                            .flex_1()
                            .flex_row()
                            .items_center()
                            .justify_end()
                            .gap(px(12.0))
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
                    ),
            )
    };

    app_window()
        .id("main")
        .title("KerygmaFlow — Assistant")
        .default_size(size(px(1120.0), px(720.0)))
        .content(main_content)
        .into_element()
    }
}

#[cfg(target_os = "ios")]
fn mobile_tab_btn(label: &'static str, idx: u8, active_tab: Signal<u8>) -> impl IntoElement {
    view()
        .flex_1()
        .items_center()
        .py(px(11.0))
        .rounded(px(10.0))
        .bg(move || {
            if active_tab.get() == idx {
                color_from_rgb(0x1D4ED8)
            } else {
                color_from_rgb(0x161B22)
            }
        })
        .on_press(move || active_tab.set(idx))
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || {
                    if active_tab.get() == idx {
                        color_from_rgb(0xFFFFFF)
                    } else {
                        color_from_rgb(0x94A3B8)
                    }
                }),
        )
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
    font_scale: Signal<f32>,
    sync_theme: impl Fn(FfiTemplateId, f32) + 'static,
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
            sync_theme(kind, font_scale.get());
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
