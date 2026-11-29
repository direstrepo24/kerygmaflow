//! KerygmaFlow Native macOS Prototype powered by `nsh` (Native Shell).
//!
//! 0% JVM · 0% UniFFI · 0% WebView · 0% QuickJS.
//! Direct zero-copy Rust calls into `kf-bible` (mmap + rkyv), `kf-domain`,
//! and `kf-llm-router` (Gemma 3 1B Metal), driving two native macOS `NSWindow`s
//! (`Assistant` + `Stage 16:9`) from the same reactive signal graph.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use kf_bible::{BibleStore, VerseSuggestion, parse_spanish_reference};
use kf_domain::{TemplateId, ThemeConfig};
use kf_llm_router::{GemmaRouterHandle, GraphRagContext, RouterAction};
use nsh_core::element::desktop::{displays, window as app_window};
use nsh_core::element::input;
use nsh_core::prelude::*;

#[derive(Clone, Debug, PartialEq)]
struct ProjectedVerse {
    reference: String,
    text: String,
    translation: String,
}

#[derive(Clone, Debug, PartialEq)]
enum GemmaState {
    Off,
    Starting,
    Active(String),
    Error(String),
}

struct CoreRuntime {
    bible: Option<BibleStore>,
    gemma: Mutex<Option<GemmaRouterHandle>>,
}

impl CoreRuntime {
    fn init() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_owned());
        let bible_path = PathBuf::from(&home).join(".kerygmaflow/bibles/RVR1960.kfb");
        let bible = BibleStore::open(&bible_path).ok();
        Self {
            bible,
            gemma: Mutex::new(None),
        }
    }

    fn resolve_verse_range(&self, start_id: u32, end_id: u32) -> Option<ProjectedVerse> {
        let store = self.bible.as_ref()?;
        let first = store.verse(start_id)?;
        let last = store.verse(end_id)?;
        let book = store
            .book_meta(first.book_id)
            .map(|b| b.name.as_str())
            .unwrap_or("Escritura");
        let reference = if first.verse == last.verse && first.chapter == last.chapter {
            format!("{} {}:{}", book, first.chapter, first.verse)
        } else {
            format!("{} {}:{}-{}", book, first.chapter, first.verse, last.verse)
        };
        let mut combined = String::new();
        for vid in start_id..=end_id {
            if let Some(v) = store.verse(vid) {
                if !combined.is_empty() {
                    combined.push(' ');
                }
                combined.push_str(v.text.as_str());
            }
        }
        Some(ProjectedVerse {
            reference,
            text: combined,
            translation: store.translation().to_owned(),
        })
    }
}

fn color_from_rgb(c: u32) -> Hsla {
    rgb(c).into()
}

fn template_label(kind: TemplateId) -> &'static str {
    match kind {
        TemplateId::CinematicStory => "Cinematic",
        TemplateId::ExpositoryEditorial => "Editorial",
        TemplateId::PureMinimal => "Minimal",
        TemplateId::HighContrastStage => "High Contrast",
    }
}

fn template_palette(kind: TemplateId) -> (u32, u32, u32) {
    // (background, foreground, accent)
    match kind {
        TemplateId::CinematicStory => (0x0B0E14, 0xF8FAFC, 0xF59E0B),
        TemplateId::ExpositoryEditorial => (0xFAF7F2, 0x1C1917, 0xB45309),
        TemplateId::PureMinimal => (0x09090B, 0xFAFAFA, 0x38BDF8),
        TemplateId::HighContrastStage => (0x000000, 0xFFFFFF, 0xFACC15),
    }
}

#[native_module("kerygmaflow/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// Renders the shared 16:9 Audience Stage content (used both in the live preview
/// inside the Assistant window and in the dedicated native Stage `NSWindow`).
fn render_stage_surface(
    projected: Signal<Option<ProjectedVerse>>,
    template: Signal<TemplateId>,
    blackout: Signal<bool>,
    is_preview: bool,
) -> impl IntoElement {
    let base_text_size = if is_preview { 18.0 } else { 44.0 };
    let ref_text_size = if is_preview { 13.0 } else { 24.0 };

    view()
        .flex_1()
        .items_center()
        .justify_center()
        .p(px(if is_preview { 20.0 } else { 64.0 }))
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
            match projected.get() {
                Some(v) => view()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(if is_preview { 10.0 } else { 28.0 }))
                    .child(
                        text(format!("«{}»", v.text))
                            .text_size(px(base_text_size))
                            .text_color(color_from_rgb(fg)),
                    )
                    .child(
                        text(format!("— {} ({})", v.reference, v.translation))
                            .text_size(px(ref_text_size))
                            .text_color(color_from_rgb(accent)),
                    )
                    .into_element(),
                None => view()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .child(
                        text("KerygmaFlow Native Stage")
                            .text_size(px(if is_preview { 16.0 } else { 36.0 }))
                            .text_color(color_from_rgb(fg)),
                    )
                    .child(
                        text("Selecciona un versículo o usa Gemma 1B para proyectar")
                            .text_size(px(if is_preview { 12.0 } else { 20.0 }))
                            .text_color(color_from_rgb(accent)),
                    )
                    .into_element(),
            }
        }))
}

#[component]
pub fn App() -> impl IntoElement {
    let runtime = Arc::new(CoreRuntime::init());
    let bible_info = match &runtime.bible {
        Some(store) => format!("📖 {} · {} versículos", store.translation(), store.verse_count()),
        None => "⚠ RVR1960.kfb no encontrada en ~/.kerygmaflow/bibles/".to_owned(),
    };

    let query = signal(String::new());
    let suggestions = signal(Vec::<VerseSuggestion>::new());
    let projected = signal(runtime.resolve_verse_range(26136, 26136)); // Juan 3:16 default if present
    let template = signal(ThemeConfig::default().template_id);
    let blackout = signal(false);
    let stage_open = signal(true);
    let gemma_state = signal(GemmaState::Off);
    let last_trace = signal("Listo · Core Rust zero-copy (0% JVM)".to_owned());

    // Search helper
    let rt_search = runtime.clone();
    let run_search = move |q: &str| {
        let trimmed = q.trim();
        if trimmed.is_empty() {
            suggestions.set(Vec::new());
            return;
        }
        if let Some(store) = &rt_search.bible {
            let empty_scope = BTreeSet::new();
            let found = store.suggest_verses(trimmed, &empty_scope, 6);
            suggestions.set(found);
        }
    };

    // Toggle Gemma 3 1B Metal
    let rt_gemma = runtime.clone();
    let toggle_gemma = move || {
        match gemma_state.get() {
            GemmaState::Starting => return,
            GemmaState::Active(_) => {
                if let Ok(mut guard) = rt_gemma.gemma.lock() {
                    if let Some(mut handle) = guard.take() {
                        handle.stop();
                    }
                }
                gemma_state.set(GemmaState::Off);
                last_trace.set("Gemma 3 1B detenido".to_owned());
                return;
            }
            GemmaState::Off | GemmaState::Error(_) => {}
        }

        gemma_state.set(GemmaState::Starting);
        last_trace.set("Iniciando llama-server + Gemma 3 1B Metal...".to_owned());
        let rt = rt_gemma.clone();
        spawn(async move {
            let result = blocking(move || {
                let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_owned());
                let model = PathBuf::from(&home)
                    .join(".kerygmaflow/models/gemma-3-1b-it-Q4_K_M.gguf");
                match GemmaRouterHandle::start(&model, 8781) {
                    Ok(handle) => {
                        let name = handle.model_name().to_owned();
                        if let Ok(mut guard) = rt.gemma.lock() {
                            *guard = Some(handle);
                        }
                        Ok(name)
                    }
                    Err(e) => Err(e.to_string()),
                }
            })
            .await;

            match result {
                Ok(Ok(name)) => {
                    gemma_state.set(GemmaState::Active(name.clone()));
                    last_trace.set(format!("● Gemma activo ({name}) en 127.0.0.1:8781"));
                }
                Ok(Err(err)) => {
                    gemma_state.set(GemmaState::Error(err.clone()));
                    last_trace.set(format!("⚠ Error Gemma: {err}"));
                }
                Err(join_err) => {
                    gemma_state.set(GemmaState::Error(join_err.to_string()));
                }
            }
        });
    };

    // Semantic inference via Gemma 3 1B Metal
    let rt_infer = runtime.clone();
    let infer_with_gemma = move || {
        let utterance = query.get().trim().to_owned();
        if utterance.is_empty() {
            last_trace.set("Escribe una frase bíblica en el buscador para inferir".to_owned());
            return;
        }
        if !matches!(gemma_state.get(), GemmaState::Active(_)) {
            last_trace.set("Activa primero el botón Gemma 1B".to_owned());
            return;
        }
        last_trace.set(format!("🧠 Gemma analizando: «{utterance}»..."));
        let rt = rt_infer.clone();
        let rt_after = rt_infer.clone();
        spawn(async move {
            let started = std::time::Instant::now();
            let res = blocking(move || {
                let guard = rt.gemma.lock().ok()?;
                let handle = guard.as_ref()?;
                let ctx = GraphRagContext {
                    utterance,
                    current_slide_title: "KerygmaFlow Native".to_owned(),
                    next_slide_title: None,
                    next_slide_keywords: vec![],
                    active_passage_ref: None,
                    candidate_verses: vec![],
                };
                match handle.classify_intent(&ctx) {
                    Ok(action) => Some(Ok(action)),
                    Err(e) => Some(Err(e.to_string())),
                }
            })
            .await;

            let ms = started.elapsed().as_millis();
            match res {
                Ok(Some(Ok(RouterAction::ProjectVerse { reference }))) => {
                    if let (Some(store), Some(parsed)) =
                        (&rt_after.bible, parse_spanish_reference(&reference))
                    {
                        if let Ok((s, e)) = store.resolve_reference(&parsed) {
                            projected.set(rt_after.resolve_verse_range(s, e));
                            blackout.set(false);
                            last_trace.set(format!(
                                "🧠 Gemma → {} proyectado en {} ms",
                                reference, ms
                            ));
                            return;
                        }
                    }
                    last_trace.set(format!("🧠 Gemma sugirió «{reference}» ({ms} ms)"));
                }
                Ok(Some(Ok(other))) => {
                    last_trace.set(format!("🧠 Gemma acción: {:?} ({ms} ms)", other));
                }
                Ok(Some(Err(e))) => {
                    last_trace.set(format!("⚠ Gemma error ({ms} ms): {e}"));
                }
                _ => {
                    last_trace.set("⚠ No se pudo consultar Gemma".to_owned());
                }
            }
        });
    };

    let rt_pick = runtime.clone();
    let main_content = move || {
        let rt_pick = rt_pick.clone();
        let bible_info_label = bible_info.clone();
        let rt_search_cb = run_search.clone();
        let toggle_gemma_cb = toggle_gemma.clone();
        let infer_cb = infer_with_gemma.clone();

        view()
            .flex_1()
            .flex_col()
            .bg(color_from_rgb(0x0D1117))
            .text_color(color_from_rgb(0xE6EDF3))
            .p(px(18.0))
            .gap(px(14.0))
            // Secondary native Stage window (16:9) sharing the exact same reactive signals
            .child(
                app_window()
                    .id("stage")
                    .title("KerygmaFlow — Stage (16:9)")
                    .default_size(size(px(960.0), px(540.0)))
                    .open(stage_open)
                    .on_open_change(move |ev| {
                        stage_open.set(ev.open);
                    })
                    .content(move || render_stage_surface(projected, template, blackout, false)),
            )
            // Top bar: Title + Bible status + Gemma status pill + Stage toggle
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        view()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                text("KerygmaFlow · Native Shell (nsh)")
                                    .text_size(px(18.0))
                                    .text_color(color_from_rgb(0xF8FAFC)),
                            )
                            .child(
                                text(move || {
                                    let n_disp = displays().len();
                                    format!("{} · {} pantalla(s) detectada(s)", bible_info_label, n_disp)
                                })
                                .text_size(px(12.0))
                                .text_color(color_from_rgb(0x94A3B8)),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            // Crystal-clear Gemma 1B status button
                            .child(
                                view()
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(move || match gemma_state.get() {
                                        GemmaState::Active(_) => color_from_rgb(0x166534),
                                        GemmaState::Starting => color_from_rgb(0x854D0E),
                                        GemmaState::Error(_) => color_from_rgb(0x991B1B),
                                        GemmaState::Off => color_from_rgb(0x1E293B),
                                    })
                                    .on_press(toggle_gemma_cb)
                                    .child(
                                        text(move || match gemma_state.get() {
                                            GemmaState::Active(_) => "● Gemma 1B ACTIVO".to_owned(),
                                            GemmaState::Starting => "◌ Iniciando Gemma...".to_owned(),
                                            GemmaState::Error(_) => "⚠ Gemma Error (Reintentar)".to_owned(),
                                            GemmaState::Off => "○ Activar Gemma 1B".to_owned(),
                                        })
                                        .text_size(px(12.0))
                                        .text_color(color_from_rgb(0xF8FAFC)),
                                    ),
                            )
                            // Stage window toggle
                            .child(
                                view()
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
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
                                                "🖥 Proyector ON"
                                            } else {
                                                "🖥 Abrir Proyector"
                                            }
                                        })
                                        .text_size(px(12.0))
                                        .text_color(color_from_rgb(0xF8FAFC)),
                                    ),
                            ),
                    ),
            )
            // Search bar + Clear + Gemma Semantic Infer
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        input()
                            .flex_1()
                            .px(px(12.0))
                            .py(px(9.0))
                            .rounded(px(8.0))
                            .bg(color_from_rgb(0x161B22))
                            .text_color(color_from_rgb(0xF8FAFC))
                            .placeholder("Buscar cita (ej. 1 Tes 5:23, Juan 3:16) o frase para Gemma...")
                            .value(query)
                            .on_change(move |txt: &str| {
                                query.set(txt.to_owned());
                                rt_search_cb(txt);
                            }),
                    )
                    .child(
                        view()
                            .px(px(10.0))
                            .py(px(9.0))
                            .rounded(px(8.0))
                            .bg(color_from_rgb(0x21262D))
                            .on_press(move || {
                                query.set(String::new());
                                suggestions.set(Vec::new());
                            })
                            .child(
                                text("✕")
                                    .text_size(px(13.0))
                                    .text_color(color_from_rgb(0x94A3B8)),
                            ),
                    )
                    .child(
                        view()
                            .px(px(12.0))
                            .py(px(9.0))
                            .rounded(px(8.0))
                            .bg(color_from_rgb(0x7C3AED))
                            .on_press(infer_cb)
                            .child(
                                text("🧠 Inferir")
                                    .text_size(px(13.0))
                                    .text_color(color_from_rgb(0xFFFFFF)),
                            ),
                    ),
            )
            // Suggestions list
            .child(dynamic(move || {
                let items = suggestions.get();
                let rt = rt_pick.clone();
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
                    let rt_item = rt.clone();
                    let label = sug.reference_label.clone();
                    let preview = sug.preview_text.clone();
                    let s_id = sug.start_id;
                    let e_id = sug.end_id;
                    list = list.child(
                        view()
                            .flex_col()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(color_from_rgb(0x1F2937))
                            .on_press(move || {
                                if let Some(v) = rt_item.resolve_verse_range(s_id, e_id) {
                                    last_trace.set(format!("Proyectado: {}", v.reference));
                                    projected.set(Some(v));
                                    blackout.set(false);
                                }
                                suggestions.set(Vec::new());
                            })
                            .child(
                                text(label)
                                    .text_size(px(13.0))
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
            // Template switcher + Blackout
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(template_pill(TemplateId::CinematicStory, template))
                    .child(template_pill(TemplateId::ExpositoryEditorial, template))
                    .child(template_pill(TemplateId::PureMinimal, template))
                    .child(template_pill(TemplateId::HighContrastStage, template))
                    .child(
                        view()
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(move || {
                                if blackout.get() {
                                    color_from_rgb(0xDC2626)
                                } else {
                                    color_from_rgb(0x334155)
                                }
                            })
                            .on_press(move || blackout.update(|b| *b = !*b))
                            .child(
                                text(move || if blackout.get() { "Quitar Blackout" } else { "Blackout" })
                                    .text_size(px(12.0))
                                    .text_color(color_from_rgb(0xFFFFFF)),
                            ),
                    ),
            )
            // Live Stage Preview container
            .child(
                view()
                    .flex_1()
                    .rounded(px(12.0))
                    .overflow_hidden()
                    .child(render_stage_surface(projected, template, blackout, true)),
            )
            // Observability / Status footer
            .child(
                text(move || last_trace.get())
                    .text_size(px(12.0))
                    .text_color(color_from_rgb(0x94A3B8)),
            )
    };

    app_window()
        .id("main")
        .title("KerygmaFlow — Assistant (Native nsh)")
        .default_size(size(px(920.0), px(660.0)))
        .content(main_content)
}

fn template_pill(kind: TemplateId, active: Signal<TemplateId>) -> impl IntoElement {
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
        .on_press(move || active.set(kind))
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
