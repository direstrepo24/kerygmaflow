//! ODD (Outcome & Observability-Driven Development) Full Sermon Replay.
//!
//! Loads the real NotebookLM presentation (`En_el_Poder_de_Su_Fuerza_(5).pptx`)
//! and replays the preacher's real talk script (`En el poder de Su fuerza.docx`)
//! paragraph-by-paragraph through `KerygmaSession::ingest_transcript`, printing a
//! full observability trace of every decision (SceneAdvanced, PassageProjected,
//! HysteresisPending, SpoilerBlocked, KeywordHighlighted, NoMatch).

use std::path::PathBuf;

use kf_ffi::{FfiStageDelta, KerygmaSession};

fn extract_docx_paragraphs(path: &str) -> Vec<String> {
    let output = std::process::Command::new("python3")
        .arg("-c")
        .arg(
            r#"
import sys, zipfile, xml.etree.ElementTree as ET
with zipfile.ZipFile(sys.argv[1]) as z:
    root = ET.fromstring(z.read("word/document.xml"))
ns = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}
for p in root.findall(".//w:p", ns):
    txt = "".join(t.text for t in p.findall(".//w:t", ns) if t.text).strip()
    if txt:
        print(txt.replace("\n", " "))
"#,
        )
        .arg(path)
        .output()
        .expect("python3 extract docx");
    assert!(output.status.success());
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

#[test]
fn odd_replay_real_sermon_docx_against_pptx() {
    let home = std::env::var("HOME").expect("HOME");
    let bible_path = PathBuf::from(&home).join(".kerygmaflow/bibles/RVR1960.kfb");
    let pptx_path = "/Users/didierrestrepo/dev/fluidtalks/kerygma-flow/docs/En_el_Poder_de_Su_Fuerza_(5).pptx";
    let docx_path = "/Users/didierrestrepo/dev/fluidtalks/kerygma-flow/docs/En el poder de Su fuerza.docx";

    let session = KerygmaSession::new_demo(bible_path.to_string_lossy().into_owned(), 700)
        .expect("init session");
    session
        .import_sermon_document(pptx_path.to_owned(), 0)
        .expect("import pptx");

    let scenes = session.get_scenes().expect("scenes");
    println!("\n=== PPTX SCENES INDEXED ({}) ===", scenes.len());
    for sc in &scenes {
        println!("  Slide {:02}: {} | sub={}", sc.index + 1, sc.title, sc.subtitle);
    }

    let paragraphs = extract_docx_paragraphs(docx_path);
    println!("\n=== ODD REPLAY TRACE ({} paragraphs) ===", paragraphs.len());

    let mut ts = 5_000u64;
    let mut scene_jumps = 0usize;
    let mut passage_projects = 0usize;
    let mut spoiler_blocks = 0usize;

    for (i, para) in paragraphs.iter().enumerate() {
        let tr = session
            .ingest_transcript(para.clone(), 0.95, ts)
            .expect("ingest");
        ts += 2_500;

        let mut delta_desc = Vec::new();
        for d in &tr.deltas {
            match d {
                FfiStageDelta::JumpToScene { scene_id } => {
                    scene_jumps += 1;
                    let title = scenes
                        .get(*scene_id as usize)
                        .map(|s| s.title.as_str())
                        .unwrap_or("?");
                    delta_desc.push(format!("SLIDE #{}: {}", scene_id + 1, title));
                }
                FfiStageDelta::ShowPassage { start_id, end_id } => {
                    passage_projects += 1;
                    let ref_str = session
                        .get_passage_verses(*start_id, *end_id)
                        .ok()
                        .and_then(|vs| {
                            let f = vs.first()?;
                            let l = vs.last()?;
                            if f.chapter == l.chapter && f.verse == l.verse {
                                Some(format!("{} {}:{}", f.book_name, f.chapter, f.verse))
                            } else {
                                Some(format!("{} {}:{}-{}", f.book_name, f.chapter, f.verse, l.verse))
                            }
                        })
                        .unwrap_or_else(|| format!("{start_id}..={end_id}"));
                    delta_desc.push(format!("VERSE({ref_str})"));
                }
                FfiStageDelta::ClearOverlay => delta_desc.push("CLEAR_OVERLAY".into()),
                FfiStageDelta::HighlightWord { word_index } => {
                    delta_desc.push(format!("HL({word_index})"));
                }
                other => delta_desc.push(format!("{other:?}")),
            }
        }
        if format!("{:?}", tr.reason).contains("Spoiler") {
            spoiler_blocks += 1;
        }

        let short_p: String = para.chars().take(72).collect();
        println!(
            "[P{:02}] S{:02}->S{:02} | {:20?} | {:38} | «{}»",
            i + 1,
            tr.scene_before + 1,
            tr.scene_after + 1,
            tr.reason,
            delta_desc.join(", "),
            short_p
        );
    }

    println!(
        "\n=== ODD SUMMARY ===\nSlides jumped: {scene_jumps} | Verses projected: {passage_projects} | Spoilers blocked: {spoiler_blocks}\n"
    );
}
