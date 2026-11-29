//! Real End-to-End verification for `nsh-app` (0% JVM, 0% UniFFI):
//! 1. Zero-copy load of authentic `RVR1960.kfb` (31,103 verses) + search latency.
//! 2. Live `llama-server` + Gemma 3 1B Metal semantic routing (`"porque tanto amó Dios"`, `"siguiente"`).
//! 3. Zero-copy citation resolution back into RVR1960 verse text.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

use kf_bible::{BibleStore, parse_spanish_reference};
use kf_llm_router::{GemmaRouterHandle, GraphRagContext, RouterAction};

#[test]
fn e2e_rvr1960_and_gemma_metal_zero_copy() {
    let home = std::env::var("HOME").expect("HOME env var");
    let bible_path = PathBuf::from(&home).join(".kerygmaflow/bibles/RVR1960.kfb");
    let model_path = PathBuf::from(&home).join(".kerygmaflow/models/gemma-3-1b-it-Q4_K_M.gguf");

    assert!(
        bible_path.exists(),
        "RVR1960.kfb debe existir en {}",
        bible_path.display()
    );
    assert!(
        model_path.exists(),
        "Gemma 3 1B GGUF debe existir en {}",
        model_path.display()
    );

    // 1. Zero-copy Bible open
    let t0 = Instant::now();
    let store = BibleStore::open(&bible_path).expect("open RVR1960.kfb");
    let open_us = t0.elapsed().as_micros();
    assert_eq!(store.translation(), "RVR1960");
    assert_eq!(store.verse_count(), 31_103);
    println!(
        "[E2E] BibleStore::open(RVR1960.kfb): {} versículos en {} µs",
        store.verse_count(),
        open_us
    );

    // 2. Two-tier autocomplete latency
    let empty_scope = BTreeSet::new();
    let t1 = Instant::now();
    let sugs = store.suggest_verses("1 Tes 5:23", &empty_scope, 5);
    let search_us = t1.elapsed().as_micros();
    assert!(!sugs.is_empty(), "Debe sugerir 1 Tesalonicenses 5:23");
    assert!(
        sugs[0].reference_label.contains("1 Tesalonicenses 5:23"),
        "Sugerencia #1 inesperada: {}",
        sugs[0].reference_label
    );
    println!(
        "[E2E] suggest_verses(\"1 Tes 5:23\") -> {} en {} µs",
        sugs[0].reference_label, search_us
    );

    // 3. Start local Gemma 3 1B Metal via llama-server
    let t2 = Instant::now();
    let mut gemma = GemmaRouterHandle::start(&model_path, 8783).expect("start Gemma 3 1B Metal");
    let boot_ms = t2.elapsed().as_millis();
    assert!(gemma.is_healthy(), "Gemma router debe estar healthy");
    println!(
        "[E2E] GemmaRouterHandle::start({}) listo en {} ms",
        gemma.model_name(),
        boot_ms
    );

    // 4. Semantic verse inference: "porque tanto amó Dios al mundo" -> Juan 3:16 -> RVR1960 text
    let t3 = Instant::now();
    let ctx_verse = GraphRagContext {
        utterance: "porque tanto amó Dios al mundo".to_owned(),
        current_slide_title: "El Poder de Su Fuerza".to_owned(),
        next_slide_title: Some("Espíritu, Alma y Cuerpo".to_owned()),
        next_slide_keywords: vec!["espiritu".into(), "alma".into(), "cuerpo".into()],
        active_passage_ref: None,
        candidate_verses: vec![],
    };
    let action_verse = gemma
        .classify_intent(&ctx_verse)
        .expect("Gemma classify_intent verse");
    let infer_verse_ms = t3.elapsed().as_millis();
    println!(
        "[E2E] Gemma(\"porque tanto amó Dios al mundo\") -> {:?} en {} ms",
        action_verse, infer_verse_ms
    );

    match action_verse {
        RouterAction::ProjectVerse { ref reference } => {
            let parsed = parse_spanish_reference(reference)
                .unwrap_or_else(|| panic!("Cita inválida de Gemma: {reference}"));
            let (s, _e) = store
                .resolve_reference(&parsed)
                .expect("Resolver cita en RVR1960.kfb");
            let v = store.verse(s).expect("Versículo encontrado");
            println!("[E2E] Resuelto zero-copy RVR1960: {} -> {}", reference, v.text);
            assert!(
                v.text.to_lowercase().contains("de tal manera amó dios"),
                "Texto RVR1960 inesperado: {}",
                v.text
            );
        }
        other => panic!("Esperaba ProjectVerse(Juan 3:16), recibí: {:?}", other),
    }

    // 5. Voice slide navigation: "sigamos con la siguiente diapositiva" -> NextSlide
    let t4 = Instant::now();
    let ctx_nav = GraphRagContext {
        utterance: "sigamos con la siguiente diapositiva".to_owned(),
        current_slide_title: "El Poder de Su Fuerza".to_owned(),
        next_slide_title: Some("Espíritu, Alma y Cuerpo".to_owned()),
        next_slide_keywords: vec!["espiritu".into(), "alma".into(), "cuerpo".into()],
        active_passage_ref: Some("Juan 3:16".to_owned()),
        candidate_verses: vec![],
    };
    let action_nav = gemma
        .classify_intent(&ctx_nav)
        .expect("Gemma classify_intent nav");
    let infer_nav_ms = t4.elapsed().as_millis();
    println!(
        "[E2E] Gemma(\"sigamos con la siguiente diapositiva\") -> {:?} en {} ms",
        action_nav, infer_nav_ms
    );
    assert_eq!(action_nav, RouterAction::NextSlide);

    gemma.stop();
}
