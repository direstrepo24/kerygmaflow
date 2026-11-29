//! Real End-to-End Spanish AUDIO Test:
//!   Spoken Spanish Audio (macOS `say -v Paulina` -> 16 kHz mono PCM WAV)
//!     -> Real Whisper Metal STT (`ggml-base.bin`)
//!     -> Hybrid Engine:
//!          Layer 1: Deterministic Connectors & Slide Commands (< 1 ms)
//!          Layer 2: Grounded Gemma 3 1B Metal + Graph-RAG (paraphrases)
//!     -> Zero-copy RVR1960.kfb + NotebookLM PPTX Slides.

use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use kf_audio_stt::{SttEngine, WhisperStt};
use kf_ffi::{FfiStageDelta, KerygmaSession};

/// Synthesizes real spoken Spanish audio (`es_MX` voice `Paulina`) into 16 kHz mono `f32` PCM samples.
fn speak_spanish_to_pcm16k(phrase: &str, slug: &str) -> Vec<f32> {
    let dir = std::env::temp_dir().join("kf-audio-e2e");
    std::fs::create_dir_all(&dir).expect("create temp audio dir");
    let aiff = dir.join(format!("{slug}.aiff"));
    let wav = dir.join(format!("{slug}.wav"));

    let status_say = Command::new("say")
        .args(["-v", "Paulina", "-r", "175", "-o"])
        .arg(&aiff)
        .arg(phrase)
        .status()
        .expect("run macOS say");
    assert!(status_say.success(), "macOS say failed for: {phrase}");

    let status_conv = Command::new("afconvert")
        .args(["-f", "WAVE", "-d", "LEI16@16000", "-c", "1"])
        .arg(&aiff)
        .arg(&wav)
        .status()
        .expect("run afconvert");
    assert!(status_conv.success(), "afconvert failed for: {phrase}");

    let raw = std::fs::read(&wav).expect("read wav");
    // Locate the "data" chunk in the RIFF/WAVE header cleanly
    let data_pos = raw
        .windows(4)
        .position(|w| w == b"data")
        .expect("WAV data chunk");
    let data_len = u32::from_le_bytes([
        raw[data_pos + 4],
        raw[data_pos + 5],
        raw[data_pos + 6],
        raw[data_pos + 7],
    ]) as usize;
    let pcm_bytes = &raw[data_pos + 8..(data_pos + 8 + data_len).min(raw.len())];

    let mut samples = Vec::with_capacity(pcm_bytes.len() / 2);
    for chunk in pcm_bytes.chunks_exact(2) {
        let s = i16::from_le_bytes([chunk[0], chunk[1]]);
        samples.push(f32::from(s) / 32768.0);
    }
    samples
}

#[test]
fn e2e_real_spanish_audio_whisper_connectors_and_gemma_hybrid() {
    let home = std::env::var("HOME").expect("HOME");
    let bible_path = PathBuf::from(&home).join(".kerygmaflow/bibles/RVR1960.kfb");
    let whisper_path = PathBuf::from(&home).join(".kerygmaflow/models/ggml-base.bin");
    let gemma_path = PathBuf::from(&home).join(".kerygmaflow/models/gemma-3-1b-it-Q4_K_M.gguf");
    let pptx_path =
        "/Users/didierrestrepo/dev/fluidtalks/kerygma-flow/docs/En_el_Poder_de_Su_Fuerza_(5).pptx";

    assert!(bible_path.exists(), "RVR1960.kfb missing");
    assert!(whisper_path.exists(), "ggml-base.bin missing");
    assert!(gemma_path.exists(), "gemma-3-1b-it-Q4_K_M.gguf missing");

    // 1. Initialize Whisper Metal STT + KerygmaSession (PPTX + RVR1960 + Gemma 3 1B Metal)
    let mut stt = WhisperStt::load(&whisper_path.to_string_lossy()).expect("load Whisper Metal");
    let session = KerygmaSession::new_demo(bible_path.to_string_lossy().into_owned(), 700)
        .expect("init session");
    session
        .import_sermon_document(pptx_path.to_owned(), 0)
        .expect("import pptx");
    let model_name = session
        .start_llm_router(gemma_path.to_string_lossy().into_owned(), 8785)
        .expect("start Gemma 3 1B Metal");
    println!("[AUDIO-E2E] Whisper Metal + RVR1960 + PPTX (14 slides) + Gemma ({model_name}) LISTOS\n");

    let mut ts = 10_000u64;

    // Helper: speak Spanish -> Whisper Metal STT -> Hybrid Engine (Connectors + Gemma 3 1B)
    let mut run_spoken = |spoken: &str, slug: &str| {
        let pcm = speak_spanish_to_pcm16k(spoken, slug);
        let dur_ms = (pcm.len() as f32 / 16.0) as u64;
        let t_stt = Instant::now();
        let transcript = stt
            .transcribe(&pcm)
            .expect("Whisper transcribe")
            .map(|out| out.text)
            .unwrap_or_default();
        let stt_ms = t_stt.elapsed().as_millis();

        let t_eng = Instant::now();
        let trace = session
            .ingest_transcript(transcript.clone(), 0.92, ts)
            .expect("ingest_transcript");
        let eng_ms = t_eng.elapsed().as_millis();
        ts += 3_000;

        println!(
            "[AUDIO-E2E] Voz({dur_ms}ms): «{spoken}»\n            Whisper({stt_ms}ms): «{transcript}»\n            Híbrido({eng_ms}ms): S{}->S{} | {:?} | {:?}",
            trace.scene_before + 1,
            trace.scene_after + 1,
            trace.reason,
            trace.deltas
        );
        (transcript, trace)
    };

    // Case 1 (Layer 1 — Command): "A continuación miremos la siguiente imagen" -> Slide #2
    let (_, tr1) = run_spoken("A continuación miremos la siguiente imagen", "c1_next");
    assert_eq!(tr1.scene_after, 1, "Audio 'siguiente imagen' debe avanzar a Slide #2");

    // Case 2 (Layer 1 — Connector + PPTX Graph): "La Escritura dice que somos espíritu, alma y cuerpo" -> 1 Tes 5:23
    let (_, tr2) = run_spoken(
        "La Escritura dice que somos espíritu, alma y cuerpo",
        "c2_spirit",
    );
    let (s2, e2) = tr2
        .deltas
        .iter()
        .find_map(|d| match d {
            FfiStageDelta::ShowPassage { start_id, end_id } => Some((start_id, end_id)),
            _ => None,
        })
        .expect("Audio 'espíritu, alma y cuerpo' debe proyectar 1 Tes 5:23");
    let v2 = &session.get_passage_verses(*s2, *e2).unwrap()[0];
    assert_eq!((v2.book_name.as_str(), v2.chapter, v2.verse), ("1 Tesalonicenses", 5, 23));

    // Case 3 (Layer 1 — Connector + RVR1960 Graph): "La palabra de Dios es viva y eficaz" -> Hebreos 4:12
    let (_, tr3) = run_spoken("La palabra de Dios es viva y eficaz", "c3_hebreos");
    let (s3, e3) = tr3
        .deltas
        .iter()
        .find_map(|d| match d {
            FfiStageDelta::ShowPassage { start_id, end_id } => Some((start_id, end_id)),
            _ => None,
        })
        .expect("Audio 'la palabra de Dios es viva y eficaz' debe proyectar Hebreos 4:12");
    let v3 = &session.get_passage_verses(*s3, *e3).unwrap()[0];
    assert_eq!((v3.book_name.as_str(), v3.chapter, v3.verse), ("Hebreos", 4, 12));

    // Case 4 (Layer 2 — Gemma 3 1B Paraphrase): "Porque tanto amó Dios al mundo" -> Juan 3:16
    let (_, tr4) = run_spoken("La Biblia nos enseña que tanto amó Dios al mundo", "c4_gemma_juan316");
    let (s4, e4) = tr4
        .deltas
        .iter()
        .find_map(|d| match d {
            FfiStageDelta::ShowPassage { start_id, end_id } => Some((start_id, end_id)),
            _ => None,
        })
        .expect("Audio paráfrasis 'tanto amó Dios al mundo' debe proyectar Juan 3:16 vía Gemma 3 1B");
    let v4 = &session.get_passage_verses(*s4, *e4).unwrap()[0];
    assert_eq!((v4.book_name.as_str(), v4.chapter, v4.verse), ("Juan", 3, 16));

    // Case 5 (Layer 1 — Command): "Volvamos a la imagen" -> ClearOverlay
    let (_, tr5) = run_spoken("Volvamos a la imagen", "c5_return");
    assert!(
        tr5.deltas
            .iter()
            .any(|d| matches!(d, FfiStageDelta::ClearOverlay)),
        "Audio 'Volvamos a la imagen' debe regresar a la diapositiva"
    );

    // Case 6 (Layer 1 — Command): "Siguiente" -> Slide #3
    let (_, tr6) = run_spoken("Siguiente", "c6_siguiente");
    assert_eq!(tr6.scene_after, 2, "Audio 'Siguiente' debe avanzar a Slide #3");

    let _ = session.stop_llm_router();
    println!("\n[AUDIO-E2E] 6/6 CASOS DE AUDIO REAL EN ESPAÑOL (Whisper Metal + Conectores + Gemma 3 1B) APROBADOS!");
}
