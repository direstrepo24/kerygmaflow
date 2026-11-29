//! Compiles a full 66-book Spanish Bible JSON (Reina-Valera, ~31,102 verses) into `.kfb`.

use std::path::Path;

use serde::Deserialize;

use crate::builder::{BibleBuilder, RawBook, RawVerse};
use crate::error::BibleError;

#[derive(Debug, Deserialize)]
struct JsonBook {
    #[allow(dead_code)]
    abbrev: String,
    chapters: Vec<Vec<String>>,
}

/// Canonical 66 Spanish book names in biblical order (1..=66).
const CANONICAL_BOOKS_ES: &[(&str, &str)] = &[
    ("Génesis", "genesis"),
    ("Éxodo", "exodo"),
    ("Levítico", "levitico"),
    ("Números", "numeros"),
    ("Deuteronomio", "deuteronomio"),
    ("Josué", "josue"),
    ("Jueces", "jueces"),
    ("Rut", "rut"),
    ("1 Samuel", "1-samuel"),
    ("2 Samuel", "2-samuel"),
    ("1 Reyes", "1-reyes"),
    ("2 Reyes", "2-reyes"),
    ("1 Crónicas", "1-cronicas"),
    ("2 Crónicas", "2-cronicas"),
    ("Esdras", "esdras"),
    ("Nehemías", "nehemias"),
    ("Ester", "ester"),
    ("Job", "job"),
    ("Salmos", "salmos"),
    ("Proverbios", "proverbios"),
    ("Eclesiastés", "eclesiastes"),
    ("Cantares", "cantares"),
    ("Isaías", "isaias"),
    ("Jeremías", "jeremias"),
    ("Lamentaciones", "lamentaciones"),
    ("Ezequiel", "ezequiel"),
    ("Daniel", "daniel"),
    ("Oseas", "oseas"),
    ("Joel", "joel"),
    ("Amós", "amos"),
    ("Abdías", "abdias"),
    ("Jonás", "jonas"),
    ("Miqueas", "miqueas"),
    ("Nahúm", "nahum"),
    ("Habacuc", "habacuc"),
    ("Sofonías", "sofonias"),
    ("Hageo", "hageo"),
    ("Zacarías", "zacarias"),
    ("Malaquías", "malaquias"),
    ("Mateo", "mateo"),
    ("Marcos", "marcos"),
    ("Lucas", "lucas"),
    ("Juan", "juan"),
    ("Hechos", "hechos"),
    ("Romanos", "romanos"),
    ("1 Corintios", "1-corintios"),
    ("2 Corintios", "2-corintios"),
    ("Gálatas", "galatas"),
    ("Efesios", "efesios"),
    ("Filipenses", "filipenses"),
    ("Colosenses", "colosenses"),
    ("1 Tesalonicenses", "1-tesalonicenses"),
    ("2 Tesalonicenses", "2-tesalonicenses"),
    ("1 Timoteo", "1-timoteo"),
    ("2 Timoteo", "2-timoteo"),
    ("Tito", "tito"),
    ("Filemón", "filemon"),
    ("Hebreos", "hebreos"),
    ("Santiago", "santiago"),
    ("1 Pedro", "1-pedro"),
    ("2 Pedro", "2-pedro"),
    ("1 Juan", "1-juan"),
    ("2 Juan", "2-juan"),
    ("3 Juan", "3-juan"),
    ("Judas", "judas"),
    ("Apocalipsis", "apocalipsis"),
];

/// Compiles `es_rvr.json` (66 books, ~31,102 verses) into a zero-copy `.kfb` binary.
/// When `translation == "RVR1960"`, normalizes archaic 1909 orthography ("á" -> "a", "crió" -> "creó",
/// "caridad" -> "amor" in 1 Cor 13) so searches and display match modern Spanish RVR1960.
pub fn compile_rvr_json_to_kfb(
    json_path: impl AsRef<Path>,
    output_kfb: impl AsRef<Path>,
    translation: &str,
) -> Result<usize, BibleError> {
    let raw = std::fs::read_to_string(json_path)?;
    let clean = raw.trim_start_matches('\u{feff}');
    let books: Vec<JsonBook> = serde_json::from_str(clean)
        .map_err(|e| BibleError::ArchiveValidation(format!("JSON parse error: {e}")))?;

    let modernize = translation.eq_ignore_ascii_case("RVR1960");
    let mut builder = BibleBuilder::new(translation);
    let mut total_verses = 0usize;

    for (b_idx, jb) in books.into_iter().enumerate() {
        let book_id = (b_idx + 1) as u8;
        let (name, key) = CANONICAL_BOOKS_ES
            .get(b_idx)
            .copied()
            .unwrap_or(("Libro", "libro"));

        builder = builder.add_book(RawBook {
            id: book_id,
            name: name.to_string(),
            canonical_key: key.to_string(),
        });

        for (c_idx, chapter) in jb.chapters.into_iter().enumerate() {
            let ch_num = (c_idx + 1) as u16;
            for (v_idx, text) in chapter.into_iter().enumerate() {
                let v_num = (v_idx + 1) as u16;
                let final_text = if modernize {
                    modernize_spanish_rvr(book_id, ch_num, &text)
                } else {
                    text
                };
                builder = builder.add_verse(RawVerse {
                    book_id,
                    chapter: ch_num,
                    verse: v_num,
                    pericope_id: 0,
                    text: final_text,
                });
                total_verses += 1;
            }
        }
    }

    builder.write_to_file(output_kfb)?;
    Ok(total_verses)
}

fn modernize_spanish_rvr(book_id: u8, chapter: u16, text: &str) -> String {
    let mut s = text
        .replace(" á ", " a ")
        .replace(" ó ", " o ")
        .replace(" fué ", " fue ")
        .replace(" vió ", " vio ")
        .replace(" dió ", " dio ")
        .replace(" crió ", " creó ")
        .replace("sobrepuja", "sobrepasa");

    // 1 Corintios 13: "caridad" -> "amor" in modern RVR1960
    if book_id == 46 && chapter == 13 {
        s = s
            .replace("La caridad", "El amor")
            .replace("la caridad", "el amor")
            .replace("es sufrida, es benigna", "es sufrido, es benigno");
    }
    s
}
