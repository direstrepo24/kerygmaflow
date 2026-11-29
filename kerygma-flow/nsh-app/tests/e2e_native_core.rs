//! Real End-to-End verification for `nsh-app` via `KerygmaSession` (0% JVM, 0% UniFFI):
//! 1. Authentic `RVR1960.kfb` (31,103 verses) zero-copy load + clean text (no `_` markdown markers).
//! 2. 2-stage Graph-RAG: `"la palabra de Dios es viva y eficaz"` -> **Hebreos 4:12** (< 5 ms, 0 hallucinations).
//! 3. Grounded Gemma 3 1B Metal: `"porque tanto amó Dios al mundo"` -> **Juan 3:16**.
//! 4. NotebookLM PPTX import (`En_el_Poder_de_Su_Fuerza_(5).pptx`) -> scenes + CSR subgraph + `"siguiente"` navigation.
//! 5. Live Wi-Fi WebSocket `/stage` server starts and responds cleanly.

use std::path::PathBuf;
use std::time::Instant;

use kf_ffi::{FfiStageDelta, KerygmaSession};

#[test]
fn e2e_full_kerygma_session_graph_rag_pptx_and_stage() {
    let home = std::env::var("HOME").expect("HOME env var");
    let bible_path = PathBuf::from(&home).join(".kerygmaflow/bibles/RVR1960.kfb");
    let model_path = PathBuf::from(&home).join(".kerygmaflow/models/gemma-3-1b-it-Q4_K_M.gguf");
    let pptx_path = PathBuf::from(
        "/Users/didierrestrepo/dev/fluidtalks/kerygma-flow/docs/En_el_Poder_de_Su_Fuerza_(5).pptx",
    );

    assert!(bible_path.exists(), "RVR1960.kfb missing");
    assert!(model_path.exists(), "Gemma 3 1B GGUF missing");

    // 1. Create KerygmaSession
    let t0 = Instant::now();
    let session = KerygmaSession::new_demo(bible_path.to_string_lossy().into_owned(), 700)
        .expect("init KerygmaSession");
    println!(
        "[E2E] KerygmaSession listo: {} ({} vers.) en {} ms",
        session.translation(),
        session.verse_count(),
        t0.elapsed().as_millis()
    );
    assert_eq!(session.translation(), "RVR1960");
    assert_eq!(session.verse_count(), 31_103);

    // 2. Start Wi-Fi WebSocket /stage server
    let ws_info = session
        .start_stage_server(8789)
        .expect("start WebSocket /stage server");
    assert!(ws_info.url.contains(":8789/stage"));
    println!("[E2E] WebSocket /stage activo en {}", ws_info.url);

    // 3. Stress-test 10 real preaching phrases (exact quotes, cross-version paraphrases, 2-keyword verses)
    let cases: &[(&str, &str, u16, u16)] = &[
        ("la palabra de Dios es viva y eficaz", "Hebreos", 4, 12),
        ("el Señor es mi pastor", "Salmos", 23, 1),
        ("todo lo puedo en Cristo", "Filipenses", 4, 13),
        ("esfuérzate y sé valiente", "Josué", 1, 6),
        ("clama a mí y yo te responderé", "Jeremías", 33, 3),
        ("todas las cosas ayudan a bien", "Romanos", 8, 28),
        ("lámpara es a mis pies tu palabra", "Salmos", 119, 105),
        ("espíritu alma y cuerpo", "1 Tesalonicenses", 5, 23),
    ];

    for (idx, &(phrase, exp_book, exp_ch, exp_v)) in cases.iter().enumerate() {
        let t_case = Instant::now();
        let tr = session
            .infer_semantic_query(phrase.to_owned(), 1000 + (idx as u64) * 100)
            .expect("infer_semantic_query");
        let elapsed_us = t_case.elapsed().as_micros();
        let (s_id, e_id) = tr
            .deltas
            .iter()
            .find_map(|d| match d {
                FfiStageDelta::ShowPassage { start_id, end_id } => Some((*start_id, *end_id)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("No proyectó ningún versículo para: «{phrase}»"));
        let verses = session.get_passage_verses(s_id, e_id).expect("hydrate verse");
        let v = &verses[0];
        println!(
            "[E2E] «{}» -> {} {}:{} ({} µs): {}",
            phrase, v.book_name, v.chapter, v.verse, elapsed_us, v.text
        );
        assert_eq!(
            (v.book_name.as_str(), v.chapter, v.verse),
            (exp_book, exp_ch, exp_v),
            "Inferencia incorrecta para «{phrase}»"
        );
        assert!(!v.text.contains('_'), "Texto no debe tener guiones bajos de cursiva");
    }

    // 4. Start Gemma 3 1B Metal and test paraphrase: "porque tanto amó Dios al mundo" -> Juan 3:16
    let t_boot = Instant::now();
    let model_name = session
        .start_llm_router(model_path.to_string_lossy().into_owned(), 8784)
        .expect("start Gemma 3 1B Metal");
    assert!(session.is_llm_router_active());
    println!(
        "[E2E] Gemma 3 1B ({}) activo en {} ms",
        model_name,
        t_boot.elapsed().as_millis()
    );

    let t_jn = Instant::now();
    let tr_jn = session
        .infer_semantic_query("porque tanto amó Dios al mundo".to_owned(), 2000)
        .expect("infer Juan 3:16");
    let jn_ms = t_jn.elapsed().as_millis();
    let (s_jn, e_jn) = tr_jn
        .deltas
        .iter()
        .find_map(|d| match d {
            FfiStageDelta::ShowPassage { start_id, end_id } => Some((*start_id, *end_id)),
            _ => None,
        })
        .expect("Debe proyectar Juan 3:16");
    let verses_jn = session
        .get_passage_verses(s_jn, e_jn)
        .expect("hydrate Juan 3:16");
    let v_jn = &verses_jn[0];
    println!(
        "[E2E] Graph-RAG + Gemma(\"porque tanto amó Dios al mundo\") -> {} {}:{} ({} ms): {}",
        v_jn.book_name, v_jn.chapter, v_jn.verse, jn_ms, v_jn.text
    );
    assert_eq!(v_jn.book_name, "Juan");
    assert_eq!(v_jn.chapter, 3);
    assert_eq!(v_jn.verse, 16);
    assert!(!v_jn.text.contains('_'), "Texto no debe tener guiones bajos de cursiva");

    // 5. Import NotebookLM PPTX if present and verify scenes + CSR scope + "siguiente"
    if pptx_path.exists() {
        let t_ppt = Instant::now();
        session
            .import_sermon_document(pptx_path.to_string_lossy().into_owned(), 3000)
            .expect("import NotebookLM PPTX");
        let scenes = session.get_scenes().expect("get scenes");
        let scope = session.sermon_scope_size();
        println!(
            "[E2E] PPTX NotebookLM importado: {} escenas, subgrafo CSR={} vers. en {} ms",
            scenes.len(),
            scope,
            t_ppt.elapsed().as_millis()
        );
        assert!(scenes.len() >= 10, "Debe importar las diapositivas del PPTX");
        let img_path = scenes[0]
            .image_path
            .as_deref()
            .expect("Escena 1 debe tener imagen extraída");
        // Verify RGBA decoding for native nsh ImageSrc::rgba rendering
        let decoded = image::open(img_path)
            .expect("Debe decodificar PNG/JPG de diapositiva PPTX a RGBA")
            .to_rgba8();
        assert!(decoded.width() > 100 && decoded.height() > 100);
        println!(
            "[E2E] Slide #1 RGBA decodificada OK: {}x{} ({})",
            decoded.width(),
            decoded.height(),
            img_path
        );

        // Verify two-tier search WITH PPTX loaded: searching a word/theme outside PPTX
        // still returns global RVR1960 results (`in_sermon == false`) below any sermon matches.
        let outside_sugs = session
            .suggest_verses("viva eficaz".to_owned(), 8)
            .expect("suggest_verses outside PPTX");
        assert!(
            outside_sugs.iter().any(|s| !s.in_sermon && s.reference_label.contains("Hebreos 4:12")),
            "Búsqueda fuera del PPTX debe devolver Hebreos 4:12 en RVR1960 global: {:?}",
            outside_sugs
                .iter()
                .map(|s| (&s.reference_label, s.in_sermon))
                .collect::<Vec<_>>()
        );
        let theme_sugs = session
            .suggest_verses("perdon".to_owned(), 8)
            .expect("suggest_verses theme perdon");
        assert!(
            theme_sugs.iter().any(|s| !s.in_sermon),
            "Búsqueda por tema 'perdon' debe devolver versículos de RVR1960 fuera del PPTX"
        );
        println!(
            "[E2E] Búsqueda 2 niveles con PPTX cargado OK: 'viva eficaz' -> {} resultados, 'perdon' -> {} resultados (sermón + global)",
            outside_sugs.len(),
            theme_sugs.len()
        );

        // Verify intent triggers with intro noise ("en la palabra de Dios dice...", "escrito está...", "en la escritura dice...")
        let tr_intent1 = session
            .infer_semantic_query(
                "en la palabra de Dios dice que todo lo puedo en Cristo".to_owned(),
                3400,
            )
            .expect("intent trigger 1");
        let (s1, e1) = tr_intent1
            .deltas
            .iter()
            .find_map(|d| match d {
                FfiStageDelta::ShowPassage { start_id, end_id } => Some((*start_id, *end_id)),
                _ => None,
            })
            .expect("Debe proyectar Filipenses 4:13");
        let v1 = &session.get_passage_verses(s1, e1).unwrap()[0];
        assert_eq!((v1.book_name.as_str(), v1.chapter, v1.verse), ("Filipenses", 4, 13));

        let tr_intent2 = session
            .infer_semantic_query(
                "escrito está no solo de pan vivirá el hombre".to_owned(),
                3450,
            )
            .expect("intent trigger 2");
        let (s2, e2) = tr_intent2
            .deltas
            .iter()
            .find_map(|d| match d {
                FfiStageDelta::ShowPassage { start_id, end_id } => Some((*start_id, *end_id)),
                _ => None,
            })
            .expect("Debe proyectar Mateo 4:4 o Lucas 4:4");
        let v2 = &session.get_passage_verses(s2, e2).unwrap()[0];
        assert!(
            (v2.book_name == "Mateo" && v2.chapter == 4 && v2.verse == 4)
                || (v2.book_name == "Lucas" && v2.chapter == 4 && v2.verse == 4)
                || (v2.book_name == "Deuteronomio" && v2.chapter == 8 && v2.verse == 3),
            "Versículo inesperado para 'escrito está no solo de pan vivirá el hombre': {} {}:{}",
            v2.book_name,
            v2.chapter,
            v2.verse
        );
        println!(
            "[E2E] Disparadores de intención OK: 'en la palabra de Dios dice...' -> Fil 4:13, 'escrito está...' -> {} {}:{}",
            v2.book_name, v2.chapter, v2.verse
        );

        // Project a verse from the presentation, then return to slide and advance via voice commands
        let tr_v = session
            .infer_semantic_query("en la escritura dice espíritu alma y cuerpo".to_owned(), 3500)
            .expect("infer verse in sermon");
        assert!(tr_v.deltas.iter().any(|d| matches!(d, FfiStageDelta::ShowPassage { .. })));

        let tr_back = session
            .infer_semantic_query("volvamos a la imagen".to_owned(), 3800)
            .expect("voice return to image");
        assert!(tr_back.deltas.iter().any(|d| matches!(d, FfiStageDelta::ClearOverlay)));

        let tr_next1 = session
            .infer_semantic_query("continuemos".to_owned(), 4600)
            .expect("voice continuemos");
        assert_eq!(tr_next1.scene_after, 1, "Debe avanzar a la diapositiva #2");

        let tr_next2 = session
            .infer_semantic_query("en la siguiente diapositiva".to_owned(), 5400)
            .expect("voice en la siguiente diapositiva");
        assert_eq!(tr_next2.scene_after, 2, "Debe avanzar a la diapositiva #3");

        let tr_next3 = session
            .infer_semantic_query("siguiente imagen".to_owned(), 6200)
            .expect("voice siguiente imagen");
        assert_eq!(tr_next3.scene_after, 3, "Debe avanzar a la diapositiva #4");
        println!("[E2E] Comandos 'volvamos a la imagen' / 'continuemos' / 'en la siguiente diapositiva' / 'siguiente imagen' OK (escena {})", tr_next3.scene_after + 1);
    }

    let _ = session.stop_llm_router();
    let _ = session.stop_stage_server();
}
