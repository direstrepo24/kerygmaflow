//! Deterministic Spanish scripture reference and range parser.
//!
//! Handles both numeric ("Efesios 1:22-23", "1 Juan 3:7") and natural spoken Spanish
//! ("Efesios uno del veintidós al veintitrés", "primera de Juan tres siete",
//!  "Salmo veintitrés versículos del uno al cuatro").

use crate::normalize::normalize_spanish;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedReference {
    pub book_id: u8,
    pub chapter: u16,
    pub start_verse: u16,
    pub end_verse: Option<u16>,
}

/// Canonical book table (normalized aliases -> 1-based canonical book_id).
const BOOK_ALIASES: &[(&[&str], u8)] = &[
    (&["genesis", "gen"], 1),
    (&["exodo", "ex"], 2),
    (&["levitico", "lev"], 3),
    (&["numeros", "num"], 4),
    (&["deuteronomio", "deut"], 5),
    (&["josue"], 6),
    (&["jueces"], 7),
    (&["rut"], 8),
    (&["1", "samuel"], 9),
    (&["primera", "samuel"], 9),
    (&["primero", "samuel"], 9),
    (&["primera", "de", "samuel"], 9),
    (&["primero", "de", "samuel"], 9),
    (&["1a", "samuel"], 9),
    (&["1a", "de", "samuel"], 9),
    (&["2", "samuel"], 10),
    (&["segunda", "de", "samuel"], 10),
    (&["segundo", "de", "samuel"], 10),
    (&["1", "reyes"], 11),
    (&["primera", "de", "reyes"], 11),
    (&["2", "reyes"], 12),
    (&["segunda", "de", "reyes"], 12),
    (&["1", "cronicas"], 13),
    (&["primera", "de", "cronicas"], 13),
    (&["2", "cronicas"], 14),
    (&["segunda", "de", "cronicas"], 14),
    (&["esdras"], 15),
    (&["nehemias"], 16),
    (&["ester"], 17),
    (&["job"], 18),
    (&["salmos"], 19),
    (&["salmo"], 19),
    (&["sal"], 19),
    (&["proverbios", "prov"], 20),
    (&["proverbio"], 20),
    (&["eclesiastes"], 21),
    (&["cantares"], 22),
    (&["isaias", "isa"], 23),
    (&["jeremias"], 24),
    (&["lamentaciones"], 25),
    (&["ezequiel"], 26),
    (&["daniel"], 27),
    (&["oseas"], 28),
    (&["joel"], 29),
    (&["amos"], 30),
    (&["abdias"], 31),
    (&["jonas"], 32),
    (&["miqueas"], 33),
    (&["nahum"], 34),
    (&["habacuc"], 35),
    (&["sofonias"], 36),
    (&["hageo"], 37),
    (&["zacarias"], 38),
    (&["malaquias"], 39),
    (&["mateo", "mt"], 40),
    (&["marcos", "mc"], 41),
    (&["lucas", "lc"], 42),
    (&["juan", "jn"], 43),
    (&["hechos"], 44),
    (&["romanos", "rom"], 45),
    (&["1", "corintios"], 46),
    (&["1co"], 46),
    (&["1", "de", "corintios"], 46),
    (&["primera", "corintios"], 46),
    (&["primera", "de", "corintios"], 46),
    (&["1a", "corintios"], 46),
    (&["1a", "de", "corintios"], 46),
    (&["1ra", "de", "corintios"], 46),
    (&["2", "corintios"], 47),
    (&["2co"], 47),
    (&["2", "de", "corintios"], 47),
    (&["segunda", "corintios"], 47),
    (&["segunda", "de", "corintios"], 47),
    (&["2a", "de", "corintios"], 47),
    (&["galatas"], 48),
    (&["efesios"], 49),
    (&["efesio"], 49),
    (&["ef"], 49),
    (&["filipenses", "fil"], 50),
    (&["colosenses", "col"], 51),
    (&["1", "tesalonicenses"], 52),
    (&["1ts"], 52),
    (&["1tes"], 52),
    (&["primera", "de", "tesalonicenses"], 52),
    (&["2", "tesalonicenses"], 53),
    (&["2ts"], 53),
    (&["2tes"], 53),
    (&["segunda", "de", "tesalonicenses"], 53),
    (&["1", "timoteo"], 54),
    (&["1ti"], 54),
    (&["1tim"], 54),
    (&["primera", "de", "timoteo"], 54),
    (&["2", "timoteo"], 55),
    (&["2ti"], 55),
    (&["2tim"], 55),
    (&["segunda", "de", "timoteo"], 55),
    (&["tito"], 56),
    (&["filemon"], 57),
    (&["hebreos", "heb"], 58),
    (&["santiago"], 59),
    (&["1", "pedro"], 60),
    (&["primera", "de", "pedro"], 60),
    (&["2", "pedro"], 61),
    (&["segunda", "de", "pedro"], 61),
    (&["1", "juan"], 62),
    (&["1", "de", "juan"], 62),
    (&["primera", "juan"], 62),
    (&["primera", "de", "juan"], 62),
    (&["primero", "de", "juan"], 62),
    (&["1a", "juan"], 62),
    (&["1a", "de", "juan"], 62),
    (&["1ra", "de", "juan"], 62),
    (&["2", "juan"], 63),
    (&["2", "de", "juan"], 63),
    (&["segunda", "juan"], 63),
    (&["segunda", "de", "juan"], 63),
    (&["3", "juan"], 64),
    (&["3", "de", "juan"], 64),
    (&["tercera", "juan"], 64),
    (&["tercera", "de", "juan"], 64),
    (&["judas"], 65),
    (&["apocalipsis", "apoc"], 66),
];

/// Parses the first valid Spanish scripture reference or range found in `utterance`.
pub fn parse_spanish_reference(utterance: &str) -> Option<ParsedReference> {
    let norm = normalize_spanish(utterance);
    let tokens: Vec<&str> = norm.split_whitespace().collect();
    if tokens.len() < 3 {
        return None;
    }

    for i in 0..tokens.len() {
        if let Some((book_id, consumed)) = match_book_at(&tokens[i..]) {
            let rest = &tokens[i + consumed..];
            if let Some((chapter, start_verse, end_verse)) = parse_chapter_and_verses(rest) {
                return Some(ParsedReference {
                    book_id,
                    chapter,
                    start_verse,
                    end_verse,
                });
            }
        }
    }
    None
}

/// Matches the longest book alias starting at `tokens[0]`.
/// Supports generic Spanish ordinal prefixes (`1`, `1a`, `1ra`, `primera`, `primero`, plus optional `de`)
/// for ALL numbered books (Samuel, Reyes, Crónicas, Corintios, Tesalonicenses, Timoteo, Pedro, Juan).
fn match_book_at(tokens: &[&str]) -> Option<(u8, usize)> {
    if let Some(m) = match_numbered_book_at(tokens) {
        return Some(m);
    }

    let mut best: Option<(u8, usize)> = None;
    for &(pattern, book_id) in BOOK_ALIASES {
        if pattern.len() <= tokens.len() && tokens[..pattern.len()] == *pattern {
            if best.map_or(true, |(_, len)| pattern.len() > len) {
                best = Some((book_id, pattern.len()));
            }
        } else if pattern.len() == 2 && !is_ordinal_or_num(pattern[0]) {
            for &single in pattern {
                if tokens[0] == single && best.map_or(true, |(_, len)| 1 > len) {
                    best = Some((book_id, 1));
                }
            }
        }
    }
    best
}

fn match_numbered_book_at(tokens: &[&str]) -> Option<(u8, usize)> {
    let ord: u8 = match *tokens.first()? {
        "1" | "1a" | "1ra" | "1o" | "1ro" | "primera" | "primero" => 1,
        "2" | "2a" | "2da" | "2o" | "2do" | "segunda" | "segundo" => 2,
        "3" | "3a" | "3ra" | "3o" | "3ro" | "tercera" | "tercero" => 3,
        _ => return None,
    };

    let mut idx = 1;
    if tokens.get(idx) == Some(&"de") {
        idx += 1;
    }
    let book_tok = *tokens.get(idx)?;
    let book_id = match (ord, book_tok) {
        (1, "samuel" | "sam") => 9,
        (2, "samuel" | "sam") => 10,
        (1, "reyes" | "rey") => 11,
        (2, "reyes" | "rey") => 12,
        (1, t) if t == "cron" || t.starts_with("cronic") => 13,
        (2, t) if t == "cron" || t.starts_with("cronic") => 14,
        (1, t) if t == "cor" || t.starts_with("corint") => 46,
        (2, t) if t == "cor" || t.starts_with("corint") => 47,
        (1, t) if t == "tes" || t.starts_with("tesal") => 52,
        (2, t) if t == "tes" || t.starts_with("tesal") => 53,
        (1, t) if t == "tim" || t.starts_with("timote") => 54,
        (2, t) if t == "tim" || t.starts_with("timote") => 55,
        (1, "pedro" | "ped") => 60,
        (2, "pedro" | "ped") => 61,
        (1, "juan" | "jn") => 62,
        (2, "juan" | "jn") => 63,
        (3, "juan" | "jn") => 64,
        _ => return None,
    };
    Some((book_id, idx + 1))
}

fn is_ordinal_or_num(tok: &str) -> bool {
    matches!(
        tok,
        "1" | "2"
            | "3"
            | "1a"
            | "2a"
            | "3a"
            | "1ra"
            | "2da"
            | "3ra"
            | "primera"
            | "primero"
            | "segunda"
            | "segundo"
            | "tercera"
            | "tercero"
    )
}

fn parse_chapter_and_verses(tokens: &[&str]) -> Option<(u16, u16, Option<u16>)> {
    let mut idx = 0;

    // Skip optional filler like "capitulo" or "cap".
    while idx < tokens.len() && matches!(tokens[idx], "capitulo" | "cap" | "en" | "el") {
        idx += 1;
    }

    let (chapter, used) = parse_spanish_number(&tokens[idx..])?;
    if chapter == 0 {
        return None;
    }
    let chapter_tok = tokens[idx];
    idx += used;

    // Whisper sometimes concatenates spoken chapter+verse into one number ("Tito 214" -> 2:14).
    // No book in the Bible has > 150 chapters (Salmos 150), so 3–4 digit values > 150 can be
    // split cleanly into (chapter, verse) when no explicit verse token follows.
    if chapter > 150 && chapter_tok.chars().all(|c| c.is_ascii_digit()) {
        let ch = chapter / 100;
        let v = chapter % 100;
        if ch >= 1 && ch <= 150 && v >= 1 {
            return Some((ch, v, None));
        }
        return None;
    }

    // Skip optional connectors between chapter and verse ("versiculo", "verso", "del", "de", "el", "v", "vv").
    let mut saw_range_prefix = false;
    while idx < tokens.len()
        && matches!(
            tokens[idx],
            "versiculo" | "versiculos" | "verso" | "versos" | "v" | "vv" | "del" | "el" | "de"
        )
    {
        if tokens[idx] == "del" {
            saw_range_prefix = true;
        }
        idx += 1;
    }

    let (mut start_verse, used) = parse_spanish_number(&tokens[idx..])?;
    if start_verse == 0 {
        return None;
    }
    let verse_tok = tokens[idx];
    idx += used;

    // Optional range connector: "al", "hasta", "hasta el", "a", "y".
    let mut end_verse = None;

    // Whisper sometimes concatenates a spoken verse range into a single 3–4 digit number
    // (e.g. "Romanos, siete. El 1820." for "Romanos 7 del 18 al 20", or "810" for "8 al 10").
    // Longest chapter in the Bible is Salmos 119 (176 verses), so any value > 176 is a range!
    if start_verse > 176 && verse_tok.chars().all(|c| c.is_ascii_digit()) {
        let split = if verse_tok.len() == 4 {
            let a = start_verse / 100;
            let b = start_verse % 100;
            (a >= 1 && b > a && b <= 176 && (b - a) <= 20).then_some((a, b))
        } else if verse_tok.len() == 3 {
            let a = start_verse / 100;
            let b = start_verse % 100;
            (a >= 1 && b > a && b <= 176 && (b - a) <= 20).then_some((a, b))
        } else {
            None
        };
        if let Some((a, b)) = split {
            start_verse = a;
            end_verse = Some(b);
            return Some((chapter, start_verse, end_verse));
        }
        return None;
    }
    if idx < tokens.len() {
        let range_skip = match tokens[idx] {
            "al" | "a" | "y" => Some(1),
            "hasta" => {
                if tokens.get(idx + 1) == Some(&"el") {
                    Some(2)
                } else {
                    Some(1)
                }
            }
            _ if saw_range_prefix => Some(0),
            _ => None,
        };
        if let Some(skip) = range_skip {
            idx += skip;
            if let Some((ev, _)) = parse_spanish_number(&tokens[idx..]) {
                if ev >= start_verse {
                    end_verse = Some(ev);
                }
            }
        } else if let Some((ev, _)) = parse_spanish_number(&tokens[idx..]) {
            // Handles numeric hyphenated ranges like "1:22-23" where punctuation normalized to space:
            // ONLY accept bare adjacent number as range if the preceding verse token was numeric digits.
            if ev > start_verse && tokens[idx - used].chars().all(|c| c.is_ascii_digit()) {
                end_verse = Some(ev);
            }
        }
    }

    Some((chapter, start_verse, end_verse))
}

/// Parses a Spanish cardinal number (digits or words, 1..=176) from the start of `tokens`.
/// Returns `(value, tokens_consumed)`.
pub fn parse_spanish_number(tokens: &[&str]) -> Option<(u16, usize)> {
    let first = *tokens.first()?;

    // 1. Direct ASCII digits ("16", "22", "119").
    if first.chars().all(|c| c.is_ascii_digit()) {
        return first.parse::<u16>().ok().map(|n| (n, 1));
    }

    // 2. Hundreds: "cien" / "ciento <rest>".
    if first == "cien" {
        return Some((100, 1));
    }
    if first == "ciento" {
        if let Some((rem, used)) = parse_under_100(&tokens[1..]) {
            return Some((100 + rem, 1 + used));
        }
        return Some((100, 1));
    }

    parse_under_100(tokens)
}

fn parse_under_100(tokens: &[&str]) -> Option<(u16, usize)> {
    let first = *tokens.first()?;

    if let Some(v) = word_to_0_29(first) {
        return Some((v, 1));
    }

    if let Some(tens) = word_to_tens(first) {
        if tokens.get(1) == Some(&"y") {
            if let Some(&unit_tok) = tokens.get(2) {
                if let Some(u) = word_to_1_9(unit_tok) {
                    return Some((tens + u, 3));
                }
            }
        }
        return Some((tens, 1));
    }

    None
}

fn word_to_1_9(w: &str) -> Option<u16> {
    match w {
        "uno" | "un" | "primero" => Some(1),
        "dos" => Some(2),
        "tres" => Some(3),
        "cuatro" => Some(4),
        "cinco" => Some(5),
        "seis" => Some(6),
        "siete" => Some(7),
        "ocho" => Some(8),
        "nueve" => Some(9),
        _ => None,
    }
}

fn word_to_0_29(w: &str) -> Option<u16> {
    if let Some(u) = word_to_1_9(w) {
        return Some(u);
    }
    match w {
        "diez" => Some(10),
        "once" => Some(11),
        "doce" => Some(12),
        "trece" => Some(13),
        "catorce" => Some(14),
        "quince" => Some(15),
        "dieciseis" => Some(16),
        "diecisiete" => Some(17),
        "dieciocho" => Some(18),
        "diecinueve" => Some(19),
        "veinte" => Some(20),
        "veintiuno" | "veintiun" => Some(21),
        "veintidos" => Some(22),
        "veintitres" => Some(23),
        "veinticuatro" => Some(24),
        "veinticinco" => Some(25),
        "veintiseis" => Some(26),
        "veintisiete" => Some(27),
        "veintiocho" => Some(28),
        "veintinueve" => Some(29),
        _ => None,
    }
}

fn word_to_tens(w: &str) -> Option<u16> {
    match w {
        "treinta" => Some(30),
        "cuarenta" => Some(40),
        "cincuenta" => Some(50),
        "sesenta" => Some(60),
        "setenta" => Some(70),
        "ochenta" => Some(80),
        "noventa" => Some(90),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_spoken_efesios_range() {
        let parsed = parse_spanish_reference("leamos en Efesios uno del veintidós al veintitrés")
            .expect("should parse Efesios 1:22-23");
        assert_eq!(
            parsed,
            ParsedReference {
                book_id: 49,
                chapter: 1,
                start_verse: 22,
                end_verse: Some(23),
            }
        );
    }

    #[test]
    fn parses_spoken_primera_de_juan() {
        let parsed = parse_spanish_reference("vamos a primera de Juan tres siete")
            .expect("should parse 1 Juan 3:7");
        assert_eq!(
            parsed,
            ParsedReference {
                book_id: 62,
                chapter: 3,
                start_verse: 7,
                end_verse: None,
            }
        );
    }

    #[test]
    fn parses_numeric_and_compound_spanish_numbers() {
        let p1 = parse_spanish_reference("Salmos 23:1-6").unwrap();
        assert_eq!(p1.book_id, 19);
        assert_eq!(p1.chapter, 23);
        assert_eq!(p1.start_verse, 1);
        assert_eq!(p1.end_verse, Some(6));

        let p2 = parse_spanish_reference("Isaías capítulo cuarenta y uno versículo diez").unwrap();
        assert_eq!(p2.book_id, 23);
        assert_eq!(p2.chapter, 41);
        assert_eq!(p2.start_verse, 10);
        assert_eq!(p2.end_verse, None);

        // Real Whisper formatting variants
        let p3 = parse_spanish_reference("Efesios 1, versículos 22 y 23").unwrap();
        assert_eq!(p3.book_id, 49);
        assert_eq!(p3.chapter, 1);
        assert_eq!(p3.start_verse, 22);
        assert_eq!(p3.end_verse, Some(23));

        let p4 = parse_spanish_reference("1ª de Juan 3:7").unwrap();
        assert_eq!(p4.book_id, 62);
        assert_eq!(p4.chapter, 3);
        assert_eq!(p4.start_verse, 7);
        assert_eq!(p4.end_verse, None);

        let p5 = parse_spanish_reference("1ª de Tesalonicenses 5:23").unwrap();
        assert_eq!(p5.book_id, 52);
        assert_eq!(p5.chapter, 5);
        assert_eq!(p5.start_verse, 23);

        let p6 = parse_spanish_reference("primera Tesalonicenses cinco veintitrés").unwrap();
        assert_eq!(p6.book_id, 52);
        assert_eq!(p6.chapter, 5);
        assert_eq!(p6.start_verse, 23);

        // Whisper concatenated digits: "Romanos, siete. El 1820." -> Romanos 7:18-20
        let p7 = parse_spanish_reference("Romanos, siete. El 1820.").unwrap();
        assert_eq!(p7.book_id, 45);
        assert_eq!(p7.chapter, 7);
        assert_eq!(p7.start_verse, 18);
        assert_eq!(p7.end_verse, Some(20));

        // Whisper concatenated chapter+verse: "Tito 214" -> Tito 2:14
        let p8 = parse_spanish_reference("en Tito 214 dice").unwrap();
        assert_eq!(p8.book_id, 56);
        assert_eq!(p8.chapter, 2);
        assert_eq!(p8.start_verse, 14);
        assert_eq!(p8.end_verse, None);
    }
}
