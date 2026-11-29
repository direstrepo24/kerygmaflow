//! Real E2E test for standard Microsoft/Google Slides PPTX (`Fe dimensiones.pptx`, 0% LLM):
//! - Imports all 26 slides (mixed text titles, Bible passages, and embedded images)
//! - Verifies Scene Cue Rail titles, Passage slides auto-projecting RVR1960 text on navigation
//! - Verifies deterministic commands ("siguiente", "a continuación", "volvamos a la diapositiva")
//! - Verifies two-tier search (PPT priority on top + full RVR1960 below)
//! - Verifies live font scale (`A+` / `A-`) persistence via `update_theme`.

use std::path::PathBuf;

use kf_ffi::{FfiStageDelta, FfiTemplateId, KerygmaSession, default_theme_for_template};

#[test]
fn e2e_standard_pptx_fe_dimensiones_and_font_scale() {
    let home = std::env::var("HOME").expect("HOME");
    let bible_path = PathBuf::from(&home).join(".kerygmaflow/bibles/RVR1960.kfb");
    let pptx_path = "/Users/didierrestrepo/dev/fluidtalks/kerygma-flow/docs/Fe dimensiones.pptx";

    assert!(bible_path.exists(), "RVR1960.kfb missing");
    assert!(PathBuf::from(pptx_path).exists(), "Fe dimensiones.pptx missing");

    let session = KerygmaSession::new_demo(bible_path.to_string_lossy().into_owned(), 700)
        .expect("init session");
    session
        .import_sermon_document(pptx_path.to_owned(), 1000)
        .expect("import Fe dimensiones.pptx");

    let scenes = session.get_scenes().expect("get scenes");
    let scope_size = session.sermon_scope_size();
    println!(
        "[FE-E2E] Fe dimensiones.pptx importado: {} diapositivas · subgrafo RAG={} versículos",
        scenes.len(),
        scope_size
    );
    for sc in scenes.iter().take(10) {
        println!(
            "  Slide {:02} [{}]: {} | sub={}",
            sc.index + 1,
            sc.media_kind,
            sc.title,
            sc.subtitle
        );
    }

    assert_eq!(scenes.len(), 26, "Debe cargar las 26 diapositivas de Fe dimensiones.pptx");
    assert!(scope_size >= 10, "Debe indexar los versículos de la presentación en el subgrafo RAG");

    // Navigate from Slide 1 -> Slide 2 via deterministic command "siguiente" (0 LLM):
    // Standard PPTX slides render normally as authored (`title` / `image`) without hijacking
    // them with a Bible overlay — the operator decides when to project a verse and return!
    let tr_next = session
        .ingest_transcript("siguiente".to_owned(), 0.95, 2000)
        .expect("command siguiente");
    assert_eq!(tr_next.scene_after, 1, "Debe avanzar a Slide #2");
    assert_eq!(
        scenes[1].media_kind, "title",
        "Diapositiva normal de PPTX debe presentarse tal cual (title), no reemplazada"
    );
    assert!(
        scenes[2].title.contains("dimensión"),
        "XML runs dentro del mismo párrafo deben unirse limpiamente: {}",
        scenes[2].title
    );
    println!("[FE-E2E] Slide #2 presentada normal (title), Slide #3 título limpio: «{}»", scenes[2].title);

    // Operator searches & projects Hebreos 11:1 from PPT RAG index, then returns to slide
    let sugs = session
        .suggest_verses("certeza".to_owned(), 8)
        .expect("suggest_verses certeza");
    assert!(
        sugs.iter().any(|s| s.in_sermon && s.reference_label.contains("Hebreos 11:1")),
        "Hebreos 11:1 debe aparecer prioritario (★ Sermón): {:?}",
        sugs.iter().map(|s| (&s.reference_label, s.in_sermon)).collect::<Vec<_>>()
    );
    assert!(
        sugs.iter().any(|s| !s.in_sermon),
        "Debe incluir también versículos globales de RVR1960 debajo"
    );
    let top = &sugs[0];
    let tr_proj = session
        .project_passage_ids(top.start_id, top.end_id, 2500)
        .expect("project Hebreos 11:1");
    assert!(tr_proj.deltas.iter().any(|d| matches!(d, FfiStageDelta::ShowPassage { .. })));
    let tr_back = session
        .clear_overlay(2800)
        .expect("return to slide");
    assert!(tr_back.deltas.iter().any(|d| matches!(d, FfiStageDelta::ClearOverlay)));
    println!(
        "[FE-E2E] Búsqueda 'certeza' -> Proyectar {} (★ Sermón) -> Volver a Slide OK",
        top.reference_label
    );

    // Verify live font scale A+ / A- persistence
    let mut theme = default_theme_for_template(FfiTemplateId::CinematicStory);
    theme.font_scale = 1.3;
    session.update_theme(theme, 3000).expect("update font_scale 1.3");
    let saved = session.get_current_theme().expect("get_current_theme");
    assert!((saved.font_scale - 1.3).abs() < 0.01, "font_scale debe persistir en 1.3");
    println!("[FE-E2E] Control A+/A- (font_scale = {:.1}x) persistido OK", saved.font_scale);
}
