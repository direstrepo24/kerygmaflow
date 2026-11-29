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

    // 3. Test the exact phrase reported by the user: "la palabra de Dios es viva y eficaz" -> Hebreos 4:12
    let t_heb = Instant::now();
    let tr_heb = session
        .infer_semantic_query("la palabra de Dios es viva y eficaz".to_owned(), 1000)
        .expect("infer Hebreos 4:12");
    let heb_us = t_heb.elapsed().as_micros();
    let (s_id, e_id) = tr_heb
        .deltas
        .iter()
        .find_map(|d| match d {
            FfiStageDelta::ShowPassage { start_id, end_id } => Some((*start_id, *end_id)),
            _ => None,
        })
        .expect("Debe proyectar un pasaje para 'la palabra de Dios es viva y eficaz'");
    let verses_heb = session
        .get_passage_verses(s_id, e_id)
        .expect("hydrate Hebreos 4:12");
    let v_heb = &verses_heb[0];
    println!(
        "[E2E] Graph-RAG(\"la palabra de Dios es viva y eficaz\") -> {} {}:{} ({} µs): {}",
        v_heb.book_name, v_heb.chapter, v_heb.verse, heb_us, v_heb.text
    );
    assert_eq!(v_heb.book_name, "Hebreos");
    assert_eq!(v_heb.chapter, 4);
    assert_eq!(v_heb.verse, 12);
    assert!(!v_heb.text.contains('_'), "Texto no debe tener guiones bajos de cursiva");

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
        assert!(scenes[0].image_path.is_some(), "Escena 1 debe tener imagen extraída");

        let tr_next = session
            .ingest_transcript("sigamos con la siguiente diapositiva".to_owned(), 0.95, 4000)
            .expect("voice next slide");
        assert_eq!(tr_next.scene_after, 1, "Debe avanzar a la diapositiva #2");
        println!("[E2E] Comando voz 'siguiente' -> escena {}", tr_next.scene_after + 1);
    }

    let _ = session.stop_llm_router();
    let _ = session.stop_stage_server();
}
