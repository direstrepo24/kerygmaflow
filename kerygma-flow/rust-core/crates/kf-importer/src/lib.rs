//! Document & presentation importer (`.pptx`, `.docx`, `.md`, `.txt`) -> indexed `Sermon` script.
//!
//! Supports BOTH text-based slides and image-only slides (e.g. NotebookLM, Canva, Keynote):
//! - Streams slide images (`ppt/media/*`) to disk with minimal RAM even for >10-50 MB `.pptx` files.
//! - Extracts speaker notes (`ppt/notesSlides/notesSlideN.xml`) when present.
//! - Runs native macOS Apple Vision offline Spanish OCR (`~/.kerygmaflow/bin/kf-vision-ocr`) on
//!   image-only slides to auto-generate voice cues and populate the sermon's CSR Bible subgraph.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use kf_bible::normalize::tokenize_spanish;
use kf_bible::{parse_spanish_reference, BibleStore};
use kf_domain::{Cue, CueKind, Scene, SceneMedia, Sermon, TemplateId, ThemeConfig};
use thiserror::Error;
use zip::ZipArchive;

#[derive(Debug, Error)]
pub enum ImportError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("ZIP archive error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Unsupported file extension: {0}")]
    UnsupportedFormat(String),
    #[error("Document contained no extractable slides or sections")]
    EmptyDocument,
}

#[derive(Debug, Clone)]
struct RawSlide {
    title: String,
    body: String,
    /// Relative asset key inside `assets_root`, e.g. `"my-sermon/slide_1.png"`.
    image_asset_key: Option<String>,
    /// Absolute disk path for OCR processing during import.
    image_abs_path: Option<PathBuf>,
}

/// Convenience wrapper importing a document without extracting slide images.
pub fn import_document_to_sermon(
    path: impl AsRef<Path>,
    bible: &BibleStore,
) -> Result<Sermon, ImportError> {
    import_document_with_assets(path, bible, None)
}

/// Imports a `.pptx`, `.docx`, `.md`, or `.txt` sermon outline into an indexed `Sermon`.
/// When `assets_root` is provided, slide images from `.pptx` (such as NotebookLM exports) are
/// extracted to `assets_root/<sermon_slug>/` and processed via offline Apple Vision OCR if needed.
pub fn import_document_with_assets(
    path: impl AsRef<Path>,
    bible: &BibleStore,
    assets_root: Option<&Path>,
) -> Result<Sermon, ImportError> {
    let path = path.as_ref();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let doc_title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Sermón Importado")
        .replace(['_', '-'], " ");
    let slug = sanitize_slug(&doc_title);

    let mut raw_slides = match ext.as_str() {
        "pptx" => extract_pptx_slides(path, &slug, assets_root)?,
        "docx" => extract_docx_sections(path)?,
        "md" | "txt" => extract_markdown_sections(path)?,
        other => return Err(ImportError::UnsupportedFormat(other.to_string())),
    };

    if raw_slides.is_empty() {
        return Err(ImportError::EmptyDocument);
    }

    // Run offline Apple Vision OCR in one batch for any image-only slides (NotebookLM / Canva).
    let ocr_targets: Vec<PathBuf> = raw_slides
        .iter()
        .filter(|s| s.body.is_empty() && s.title.starts_with("Diapositiva "))
        .filter_map(|s| s.image_abs_path.clone())
        .collect();

    if !ocr_targets.is_empty() {
        let ocr_map = run_apple_vision_ocr(&ocr_targets);
        for slide in &mut raw_slides {
            if let Some(ref abs) = slide.image_abs_path {
                let key = abs.to_string_lossy().to_string();
                if let Some(ocr_text) = ocr_map.get(&key) {
                    let lines: Vec<&str> = ocr_text
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .collect();
                    if !lines.is_empty() {
                        slide.title = lines[0].to_string();
                        slide.body = lines[1..].join(" ");
                    }
                }
            }
        }
    }

    let mut scenes = Vec::with_capacity(raw_slides.len());
    for (idx, slide) in raw_slides.into_iter().enumerate() {
        let combined = format!("{} {}", slide.title, slide.body);
        let parsed = parse_spanish_reference(&combined)
            .and_then(|pr| bible.resolve_reference(&pr).ok());

        let (media, cues) = if let Some(asset_key) = slide.image_asset_key {
            // Image-based slide (NotebookLM/Canva): project the original 16:9 image,
            // while attaching ScriptureRef + KeywordSequence cues from OCR/notes!
            let mut scene_cues = Vec::new();
            if let Some((start_id, end_id)) = parsed {
                scene_cues.push(Cue {
                    id: (idx as u32) * 10 + 1,
                    kind: CueKind::ScriptureRef { start_id, end_id },
                    min_confidence: 0.70,
                });
            }
            if idx > 0 {
                let kws = extract_distinctive_keywords(&slide.title, &slide.body);
                if kws.len() >= 2 {
                    scene_cues.push(Cue {
                        id: (idx as u32) * 10 + 2,
                        kind: CueKind::KeywordSequence(kws),
                        min_confidence: 0.70,
                    });
                }
                let trigger = build_trigger_phrase(&slide.title, &slide.body);
                if trigger.split_whitespace().count() >= 2 {
                    scene_cues.push(Cue {
                        id: (idx as u32) * 10 + 3,
                        kind: CueKind::TriggerPhrase(trigger),
                        min_confidence: 0.72,
                    });
                }
            }
            (
                SceneMedia::ImageAsset {
                    asset_key,
                    vignette: 0.0,
                },
                scene_cues,
            )
        } else if let Some((start_id, end_id)) = parsed {
            let mut scene_cues = vec![Cue {
                id: (idx as u32) * 10 + 1,
                kind: CueKind::ScriptureRef { start_id, end_id },
                min_confidence: 0.70,
            }];
            if slide.title.split_whitespace().count() >= 2 {
                scene_cues.push(Cue {
                    id: (idx as u32) * 10 + 2,
                    kind: CueKind::TriggerPhrase(slide.title.clone()),
                    min_confidence: 0.75,
                });
            }
            (
                SceneMedia::Passage {
                    start_id,
                    end_id,
                    keywords: vec![],
                },
                scene_cues,
            )
        } else {
            let trigger = build_trigger_phrase(&slide.title, &slide.body);
            let scene_cues = if idx > 0 && !trigger.is_empty() {
                vec![Cue {
                    id: (idx as u32) * 10 + 1,
                    kind: CueKind::TriggerPhrase(trigger),
                    min_confidence: 0.72,
                }]
            } else {
                vec![]
            };
            (
                SceneMedia::TitleCard {
                    title: slide.title.clone(),
                    subtitle: if slide.body.is_empty() {
                        None
                    } else {
                        Some(slide.body.clone())
                    },
                },
                scene_cues,
            )
        };

        scenes.push(Scene {
            index: idx as u32,
            title: slide.title,
            media,
            cues,
        });
    }

    Ok(Sermon {
        id: format!("imported-{slug}"),
        title: doc_title,
        speaker: "Importado".to_string(),
        default_theme: ThemeConfig::for_template(TemplateId::CinematicStory),
        scenes,
    })
}

fn extract_pptx_slides(
    path: &Path,
    slug: &str,
    assets_root: Option<&Path>,
) -> Result<Vec<RawSlide>, ImportError> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)?;

    let mut slide_entries: Vec<(u32, String)> = Vec::new();
    for i in 0..archive.len() {
        let name = archive.by_index(i)?.name().to_string();
        if let Some(rest) = name.strip_prefix("ppt/slides/slide") {
            if let Some(num_str) = rest.strip_suffix(".xml") {
                if let Ok(num) = num_str.parse::<u32>() {
                    slide_entries.push((num, name));
                }
            }
        }
    }
    slide_entries.sort_by_key(|(num, _)| *num);

    if let Some(root) = assets_root {
        let _ = std::fs::create_dir_all(root.join(slug));
    }

    let mut slides = Vec::new();
    for (num, entry_name) in slide_entries {
        let mut xml = String::new();
        archive.by_name(&entry_name)?.read_to_string(&mut xml)?;
        let lines = extract_xml_tag_texts(&xml, "a:t");

        // Also read speaker notes if present (`ppt/notesSlides/notesSlide{num}.xml`).
        let notes_name = format!("ppt/notesSlides/notesSlide{num}.xml");
        let notes_text = if let Ok(mut nf) = archive.by_name(&notes_name) {
            let mut nxml = String::new();
            let _ = nf.read_to_string(&mut nxml);
            extract_xml_tag_texts(&nxml, "a:t").join(" ")
        } else {
            String::new()
        };

        // Check `ppt/slides/_rels/slide{num}.xml.rels` for embedded slide images (`../media/*`).
        let rels_name = format!("ppt/slides/_rels/slide{num}.xml.rels");
        let media_zip_path = if let Ok(mut rf) = archive.by_name(&rels_name) {
            let mut rxml = String::new();
            let _ = rf.read_to_string(&mut rxml);
            extract_first_media_target(&rxml)
        } else {
            None
        };

        let mut image_asset_key = None;
        let mut image_abs_path = None;
        if let (Some(zip_media), Some(root)) = (media_zip_path, assets_root) {
            if let Ok(mut img_entry) = archive.by_name(&zip_media) {
                let ext = Path::new(&zip_media)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("png")
                    .to_ascii_lowercase();
                let rel_key = format!("{slug}/slide_{num}.{ext}");
                let dest = root.join(&rel_key);
                if let Ok(mut out_file) = File::create(&dest) {
                    if std::io::copy(&mut img_entry, &mut out_file).is_ok() {
                        image_asset_key = Some(rel_key);
                        image_abs_path = Some(dest);
                    }
                }
            }
        }

        // Skip completely empty slides (neither text, notes, nor image).
        if lines.is_empty() && notes_text.is_empty() && image_asset_key.is_none() {
            continue;
        }

        let title = if !lines.is_empty() {
            lines[0].clone()
        } else {
            format!("Diapositiva {num}")
        };
        let mut body_parts = Vec::new();
        if lines.len() > 1 {
            body_parts.push(lines[1..].join(" "));
        }
        if !notes_text.is_empty() {
            body_parts.push(notes_text);
        }

        slides.push(RawSlide {
            title,
            body: body_parts.join(" ").trim().to_string(),
            image_asset_key,
            image_abs_path,
        });
    }
    Ok(slides)
}

/// Finds the first image relationship target (`Target="../media/image1.png"`) in a slide `.rels` XML.
fn extract_first_media_target(rels_xml: &str) -> Option<String> {
    let mut rest = rels_xml;
    while let Some(pos) = rest.find("Target=\"") {
        let after = &rest[pos + 8..];
        let Some(end) = after.find('"') else {
            break;
        };
        let target = &after[..end];
        let lower = target.to_ascii_lowercase();
        let is_img = lower.ends_with(".png")
            || lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
            || lower.ends_with(".webp");
        if is_img {
            if let Some(stripped) = target.strip_prefix("../") {
                return Some(format!("ppt/{stripped}"));
            } else if target.starts_with("media/") {
                return Some(format!("ppt/{target}"));
            } else if target.starts_with("/ppt/") {
                return Some(target.trim_start_matches('/').to_string());
            }
        }
        rest = &after[end + 1..];
    }
    None
}

/// Calls `~/.kerygmaflow/bin/kf-vision-ocr` (Apple Vision offline OCR) if available on macOS.
fn run_apple_vision_ocr(paths: &[PathBuf]) -> BTreeMap<String, String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let bin = PathBuf::from(home).join(".kerygmaflow/bin/kf-vision-ocr");
    if !bin.exists() {
        return BTreeMap::new();
    }
    let Ok(output) = Command::new(bin).args(paths).output() else {
        return BTreeMap::new();
    };
    if !output.status.success() {
        return BTreeMap::new();
    }
    serde_json::from_slice(&output.stdout).unwrap_or_default()
}

fn extract_docx_sections(path: &Path) -> Result<Vec<RawSlide>, ImportError> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)?;
    let mut xml = String::new();
    archive.by_name("word/document.xml")?.read_to_string(&mut xml)?;

    let mut paragraphs = Vec::new();
    for chunk in xml.split("<w:p") {
        let runs = extract_xml_tag_texts(chunk, "w:t");
        let para = runs.join("").trim().to_string();
        if !para.is_empty() {
            paragraphs.push(para);
        }
    }

    let mut slides = Vec::new();
    for para in paragraphs {
        let mut parts = para.splitn(2, '\n');
        let title = parts.next().unwrap_or("").trim().to_string();
        let body = parts.next().unwrap_or("").trim().to_string();
        if !title.is_empty() {
            slides.push(RawSlide {
                title,
                body,
                image_asset_key: None,
                image_abs_path: None,
            });
        }
    }
    Ok(slides)
}

fn extract_markdown_sections(path: &Path) -> Result<Vec<RawSlide>, ImportError> {
    let content = std::fs::read_to_string(path)?;
    let mut slides = Vec::new();
    let mut cur_title = String::new();
    let mut cur_body = Vec::new();

    let flush = |title: &mut String, body: &mut Vec<String>, out: &mut Vec<RawSlide>| {
        if !title.is_empty() || !body.is_empty() {
            let t = if title.is_empty() {
                body.remove(0)
            } else {
                std::mem::take(title)
            };
            let b = body.join(" ").trim().to_string();
            body.clear();
            out.push(RawSlide {
                title: t,
                body: b,
                image_asset_key: None,
                image_abs_path: None,
            });
        }
    };

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line == "---" {
            flush(&mut cur_title, &mut cur_body, &mut slides);
        } else if let Some(heading) = line.strip_prefix('#') {
            flush(&mut cur_title, &mut cur_body, &mut slides);
            cur_title = heading.trim_start_matches('#').trim().to_string();
        } else if line.is_empty() {
            if cur_title.is_empty() && !cur_body.is_empty() {
                flush(&mut cur_title, &mut cur_body, &mut slides);
            }
        } else {
            cur_body.push(line.to_string());
        }
    }
    flush(&mut cur_title, &mut cur_body, &mut slides);
    Ok(slides)
}

fn extract_xml_tag_texts(xml: &str, tag: &str) -> Vec<String> {
    let open_prefix = format!("<{tag}");
    let close_tag = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = xml;

    while let Some(start) = rest.find(&open_prefix) {
        let after_open = &rest[start + open_prefix.len()..];
        let Some(gt_pos) = after_open.find('>') else {
            break;
        };
        if gt_pos > 0 && after_open.as_bytes()[gt_pos - 1] == b'/' {
            rest = &after_open[gt_pos + 1..];
            continue;
        }
        let content_start = &after_open[gt_pos + 1..];
        let Some(end_pos) = content_start.find(&close_tag) else {
            break;
        };
        let raw_text = &content_start[..end_pos];
        let decoded = decode_xml_entities(raw_text).trim().to_string();
        if !decoded.is_empty() {
            out.push(decoded);
        }
        rest = &content_start[end_pos + close_tag.len()..];
    }
    out
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn sanitize_slug(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "sermon".to_string()
    } else {
        trimmed
    }
}

fn extract_distinctive_keywords(title: &str, body: &str) -> Vec<String> {
    const STOP: &[&str] = &[
        "para", "como", "pero", "todo", "toda", "todos", "todas", "porque", "sobre", "este",
        "esta", "diapositiva", "donde", "cuando", "quien", "entre", "dios", "cristo", "jesus",
        "senor", "nuestro", "nuestra", "sino", "contra", "hacia", "desde", "hasta", "tambien",
        "puede", "somos", "tiene", "tienen", "hacer", "decir", "dice", "rvr1960", "notebooklm",
    ];
    let combined = format!("{title} {body}");
    let mut out = Vec::new();
    for tok in tokenize_spanish(&combined) {
        if tok.len() >= 4 && !STOP.contains(&tok.as_str()) && !out.contains(&tok) {
            out.push(tok);
            if out.len() >= 10 {
                break;
            }
        }
    }
    out
}

fn build_trigger_phrase(title: &str, body: &str) -> String {
    let source = if title.split_whitespace().count() >= 2 && !title.starts_with("Diapositiva ") {
        title
    } else {
        body
    };
    source
        .split_whitespace()
        .take(5)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use kf_bible::{build_sample_rvr1960_kfb, BibleStore};
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;

    use super::*;

    #[test]
    fn imports_pptx_and_markdown_indexing_scripture_scenes() {
        let dir = tempdir().unwrap();
        let kfb_path = dir.path().join("sample.kfb");
        build_sample_rvr1960_kfb(&kfb_path).unwrap();
        let bible = BibleStore::open(&kfb_path).unwrap();

        let pptx_path = dir.path().join("sermon_domingo.pptx");
        {
            let f = File::create(&pptx_path).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            let opts = SimpleFileOptions::default();

            zip.start_file("ppt/slides/slide1.xml", opts).unwrap();
            zip.write_all(
                br#"<p:sld><a:t>La Paz de Dios</a:t><a:t>Mensaje expositivo</a:t></p:sld>"#,
            )
            .unwrap();

            zip.start_file("ppt/slides/slide2.xml", opts).unwrap();
            zip.write_all(
                br#"<p:sld><a:t>Lectura Central</a:t><a:t>Efesios 1:22-23</a:t></p:sld>"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }

        let sermon = import_document_to_sermon(&pptx_path, &bible).unwrap();
        assert_eq!(sermon.scenes.len(), 2);
        assert!(matches!(sermon.scenes[0].media, SceneMedia::TitleCard { .. }));
        assert!(matches!(sermon.scenes[1].media, SceneMedia::Passage { .. }));

        let md_path = dir.path().join("bosquejo.md");
        std::fs::write(
            &md_path,
            "# Introducción\nDios es fiel\n\n## El Buen Pastor\nSalmos 23:1-4\n",
        )
        .unwrap();
        let md_sermon = import_document_to_sermon(&md_path, &bible).unwrap();
        assert_eq!(md_sermon.scenes.len(), 2);
        assert!(matches!(md_sermon.scenes[1].media, SceneMedia::Passage { .. }));
    }

    #[test]
    fn imports_image_only_notebooklm_style_pptx_and_extracts_assets() {
        let dir = tempdir().unwrap();
        let kfb_path = dir.path().join("sample.kfb");
        let assets_dir = dir.path().join("assets");
        build_sample_rvr1960_kfb(&kfb_path).unwrap();
        let bible = BibleStore::open(&kfb_path).unwrap();

        let pptx_path = dir.path().join("notebooklm_deck.pptx");
        {
            let f = File::create(&pptx_path).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            let opts = SimpleFileOptions::default();

            // Slide 1 with ZERO `<a:t>` text (pure image slide like NotebookLM)
            zip.start_file("ppt/slides/slide1.xml", opts).unwrap();
            zip.write_all(br#"<p:sld><p:cSld><p:spTree><p:pic/></p:spTree></p:cSld></p:sld>"#)
                .unwrap();

            zip.start_file("ppt/slides/_rels/slide1.xml.rels", opts)
                .unwrap();
            zip.write_all(
                br#"<Relationships><Relationship Id="rId1" Target="../media/image1.png"/></Relationships>"#,
            )
            .unwrap();

            // Minimal valid PNG header bytes
            zip.start_file("ppt/media/image1.png", opts).unwrap();
            zip.write_all(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
                .unwrap();
            zip.finish().unwrap();
        }

        let sermon =
            import_document_with_assets(&pptx_path, &bible, Some(&assets_dir)).unwrap();
        assert_eq!(sermon.scenes.len(), 1);
        let SceneMedia::ImageAsset { asset_key, .. } = &sermon.scenes[0].media else {
            panic!("Expected ImageAsset for NotebookLM image-only slide");
        };
        assert!(assets_dir.join(asset_key).exists());
    }
}
