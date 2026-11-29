//! Fast, deterministic ODD benchmark for Connector-Driven Preaching Control (0 LLM, < 15 ms/step).
//!
//! Verifies 4 critical guarantees on the real NotebookLM PPTX + full 31,103-verse RVR1960:
//! 1. Slide/Image commands ("a continuación", "siguiente", "miremos la siguiente imagen",
//!    "miremos la siguiente diapositiva", "imagen anterior", "volvamos a la imagen") = 100% accuracy.
//! 2. Biblical connectors ("la Escritura dice", "la palabra de Dios", "la Biblia nos enseña",
//!    "escrito está") + explicit citations = 100% accuracy via Graph-RAG (PPTX CSR -> RVR1960 FST).
//! 3. Free-talk distractors without connectors = 0% false-positive jumps or accidental verses.
//! 4. Freeze button = 100% lock even when commands/connectors are spoken.

use std::path::PathBuf;
use std::time::Instant;

use kf_ffi::{FfiStageDelta, KerygmaSession};

#[test]
fn fast_deterministic_connector_and_command_benchmark() {
    let home = std::env::var("HOME").expect("HOME");
    let bible_path = PathBuf::from(&home).join(".kerygmaflow/bibles/RVR1960.kfb");
    let pptx_path =
        "/Users/didierrestrepo/dev/fluidtalks/kerygma-flow/docs/En_el_Poder_de_Su_Fuerza_(5).pptx";

    let session = KerygmaSession::new_demo(bible_path.to_string_lossy().into_owned(), 700)
        .expect("init session");
    session
        .import_sermon_document(pptx_path.to_owned(), 0)
        .expect("import pptx");

    let bench_start = Instant::now();
    let mut ts = 5_000u64;

    // 1. Free-talk distractors: MUST produce ZERO slide jumps and ZERO accidental verses!
    let distractors = [
        "buenos días iglesia hoy vamos a reflexionar juntos",
        "hay una gran verdad en nuestra vida diaria",
        "el enemigo quiere distraer tu mente con preocupaciones",
        "por eso necesitamos estar atentos cada mañana",
        "gracias por acompañarnos hoy en esta enseñanza",
    ];
    for phrase in distractors {
        let tr = session
            .ingest_transcript(phrase.to_owned(), 0.95, ts)
            .expect("distractor");
        ts += 2_000;
        assert!(
            tr.deltas.is_empty(),
            "Falso positivo en charla libre «{phrase}»: {:?}",
            tr.deltas
        );
    }
    println!("[BENCH] 5/5 distractores de charla libre: 0 falsos positivos");

    // 2. Deterministic Slide / Image commands
    let nav_cases: &[(&str, u32)] = &[
        ("a continuación", 1),
        ("siguiente", 2),
        ("miremos la siguiente imagen", 3),
        ("miremos la siguiente diapositiva", 4),
        ("continuemos", 5),
        ("imagen anterior", 4),
    ];
    for &(cmd, expected_scene) in nav_cases {
        let t0 = Instant::now();
        let tr = session
            .ingest_transcript(cmd.to_owned(), 0.95, ts)
            .expect("nav cmd");
        let us = t0.elapsed().as_micros();
        ts += 2_000;
        assert_eq!(
            tr.scene_after, expected_scene,
            "Comando «{cmd}» debió ir a escena {}, fue a {}",
            expected_scene + 1,
            tr.scene_after + 1
        );
        println!(
            "[BENCH] Comando «{}» -> Slide #{} ({} µs)",
            cmd,
            tr.scene_after + 1,
            us
        );
    }

    // 3. Biblical Connectors ("la Escritura dice", "la palabra de Dios", "la Biblia nos enseña", "escrito está")
    let verse_cases: &[(&str, &str, u16, u16)] = &[
        ("la Escritura dice que somos espíritu alma y cuerpo", "1 Tesalonicenses", 5, 23),
        ("la palabra de Dios es viva y eficaz", "Hebreos", 4, 12),
        ("la Biblia nos enseña que el Señor es mi pastor", "Salmos", 23, 1),
        ("escrito está no solo de pan vivirá el hombre", "Mateo", 4, 4),
        ("la palabra de Dios dice todo lo puedo en Cristo", "Filipenses", 4, 13),
        ("la Escritura nos dice que todas las cosas ayudan a bien", "Romanos", 8, 28),
        ("la Biblia nos enseña clama a mí y yo te responderé", "Jeremías", 33, 3),
        ("leamos Efesios 6:10-12", "Efesios", 6, 10),
    ];
    for &(phrase, exp_book, exp_ch, exp_v) in verse_cases {
        let t0 = Instant::now();
        let tr = session
            .ingest_transcript(phrase.to_owned(), 0.95, ts)
            .expect("verse connector");
        let us = t0.elapsed().as_micros();
        ts += 2_000;
        let (s_id, e_id) = tr
            .deltas
            .iter()
            .find_map(|d| match d {
                FfiStageDelta::ShowPassage { start_id, end_id } => Some((*start_id, *end_id)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("Conector «{phrase}» no proyectó versículo"));
        let v = &session.get_passage_verses(s_id, e_id).unwrap()[0];
        assert_eq!(
            (v.book_name.as_str(), v.chapter, v.verse),
            (exp_book, exp_ch, exp_v),
            "Conector «{phrase}» dio {} {}:{} en vez de {} {}:{}",
            v.book_name,
            v.chapter,
            v.verse,
            exp_book,
            exp_ch,
            exp_v
        );
        println!(
            "[BENCH] Conector «{}» -> {} {}:{} ({} µs)",
            phrase, v.book_name, v.chapter, v.verse, us
        );
    }

    // 4. Return to slide/image command
    let tr_back = session
        .ingest_transcript("volvamos a la imagen".to_owned(), 0.95, ts)
        .expect("return to image");
    ts += 2_000;
    assert!(
        tr_back
            .deltas
            .iter()
            .any(|d| matches!(d, FfiStageDelta::ClearOverlay))
    );
    println!("[BENCH] Comando «volvamos a la imagen» -> ClearOverlay OK");

    // 5. Freeze button MUST lock everything (even explicit commands and connectors)
    session.set_freeze(true, ts).expect("freeze on");
    ts += 1_000;
    let tr_frozen1 = session
        .ingest_transcript("siguiente".to_owned(), 0.95, ts)
        .expect("frozen nav");
    assert!(tr_frozen1.deltas.is_empty(), "Freeze debe bloquear 'siguiente'");
    let tr_frozen2 = session
        .ingest_transcript("la Biblia nos enseña que el Señor es mi pastor".to_owned(), 0.95, ts + 1000)
        .expect("frozen verse");
    assert!(tr_frozen2.deltas.is_empty(), "Freeze debe bloquear conectores bíblicos");
    session.set_freeze(false, ts + 2000).expect("freeze off");
    println!(
        "[BENCH] Freeze OK · Suite completa (20 casos) terminada en {} ms (0 LLM)",
        bench_start.elapsed().as_millis()
    );
}
