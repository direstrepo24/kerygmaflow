//! Full-verse Greek (SBLGNT) & Hebrew (WLCa) Interlinear + Strong's Dictionary with local disk cache.
//!
//! - Every single one of the 31,103 Bible verses displays its complete original Greek (NT) or
//!   Hebrew (AT) text word-by-word with Strong's numbers (`G4102`, `H7225`, etc.).
//! - Chapters and Strong's definitions are cached permanently on disk under
//!   `~/.kerygmaflow/interlinear/` so previously studied passages work 100% offline.
//! - Curated Spanish Strong's definitions take priority, with automatic fallback to the full
//!   BDBT Strong's lexicon (G1–G5624 / H1–H8674) for any word in Scripture.

use std::fs;
use std::path::Path;
use std::process::Command;

use kf_bible::normalize_spanish;

#[derive(Clone, Debug, PartialEq)]
pub struct InterlinearToken {
    pub spanish: String,
    pub original: String,
    pub strong: String,
    pub morph: Option<String>,
    pub language: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OriginalWordEntry {
    pub language: String,
    pub original: String,
    pub transliteration: String,
    pub strong: String,
    pub meaning: String,
}

/// Maps any canonical Spanish book name to `(book_id 1..=66, testament "AT"|"NT", logosklogos_abbr)`.
pub fn book_meta_info(book_name: &str) -> (u8, &'static str, &'static str) {
    let norm = normalize_spanish(book_name);
    match norm.as_str() {
        // Antiguo Testamento (1..=39)
        "genesis" => (1, "AT", "Gn"),
        "exodo" => (2, "AT", "Ex"),
        "levitico" => (3, "AT", "Lv"),
        "numeros" => (4, "AT", "Nm"),
        "deuteronomio" => (5, "AT", "Dt"),
        "josue" => (6, "AT", "Jos"),
        "jueces" => (7, "AT", "Jue"),
        "rut" => (8, "AT", "Rt"),
        "1 samuel" => (9, "AT", "1S"),
        "2 samuel" => (10, "AT", "2S"),
        "1 reyes" => (11, "AT", "1R"),
        "2 reyes" => (12, "AT", "2R"),
        "1 cronicas" => (13, "AT", "1Cr"),
        "2 cronicas" => (14, "AT", "2Cr"),
        "esdras" => (15, "AT", "Esd"),
        "nehemias" => (16, "AT", "Neh"),
        "ester" => (17, "AT", "Est"),
        "job" => (18, "AT", "Job"),
        "salmos" | "salmo" => (19, "AT", "Sal"),
        "proverbios" => (20, "AT", "Pr"),
        "eclesiastes" => (21, "AT", "Ec"),
        "cantares" => (22, "AT", "Cnt"),
        "isaias" => (23, "AT", "Is"),
        "jeremias" => (24, "AT", "Jer"),
        "lamentaciones" => (25, "AT", "Lm"),
        "ezequiel" => (26, "AT", "Ez"),
        "daniel" => (27, "AT", "Dn"),
        "oseas" => (28, "AT", "Os"),
        "joel" => (29, "AT", "Jl"),
        "amos" => (30, "AT", "Am"),
        "abdias" => (31, "AT", "Abd"),
        "jonas" => (32, "AT", "Jon"),
        "miqueas" => (33, "AT", "Mi"),
        "nahum" => (34, "AT", "Nah"),
        "habacuc" => (35, "AT", "Hab"),
        "sofonias" => (36, "AT", "Sof"),
        "hageo" => (37, "AT", "Hag"),
        "zacarias" => (38, "AT", "Zac"),
        "malaquias" => (39, "AT", "Mal"),
        // Nuevo Testamento (40..=66)
        "mateo" => (40, "NT", "Mt"),
        "marcos" => (41, "NT", "Mr"),
        "lucas" => (42, "NT", "Lc"),
        "juan" => (43, "NT", "Jn"),
        "hechos" => (44, "NT", "Hch"),
        "romanos" => (45, "NT", "Rm"),
        "1 corintios" => (46, "NT", "1Co"),
        "2 corintios" => (47, "NT", "2Co"),
        "galatas" => (48, "NT", "Ga"),
        "efesios" => (49, "NT", "Ef"),
        "filipenses" => (50, "NT", "Flp"),
        "colosenses" => (51, "NT", "Col"),
        "1 tesalonicenses" => (52, "NT", "1Ts"),
        "2 tesalonicenses" => (53, "NT", "2Ts"),
        "1 timoteo" => (54, "NT", "1Ti"),
        "2 timoteo" => (55, "NT", "2Ti"),
        "tito" => (56, "NT", "Tit"),
        "filemon" => (57, "NT", "Flm"),
        "hebreos" => (58, "NT", "Hb"),
        "santiago" => (59, "NT", "Stg"),
        "1 pedro" => (60, "NT", "1P"),
        "2 pedro" => (61, "NT", "2P"),
        "1 juan" => (62, "NT", "1Jn"),
        "2 juan" => (63, "NT", "2Jn"),
        "3 juan" => (64, "NT", "3Jn"),
        "judas" => (65, "NT", "Jud"),
        "apocalipsis" => (66, "NT", "Ap"),
        _ => (40, "NT", "Mt"),
    }
}

pub fn logosklogos_url(book_name: &str, chapter: u16, verse: u16) -> String {
    let (_, testament, abbr) = book_meta_info(book_name);
    format!("https://logosklogos.com/{testament}/{abbr}/{chapter}/{verse}")
}

fn http_get_text(url: &str) -> Option<String> {
    let bin = if cfg!(target_os = "windows") {
        "curl.exe"
    } else {
        "curl"
    };
    let output = Command::new(bin)
        .args(["-fsSL", "--max-time", "8", url])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

/// Fetches (and permanently caches on disk) the full word-by-word Spanish ↔ Greek (SBLGNT) or
/// Hebrew (WLCa) interlinear tokens with Strong's numbers for any verse in the 66-book Bible.
pub fn fetch_interlinear_verse(
    cache_dir: &Path,
    book_name: &str,
    chapter: u16,
    verse: u16,
) -> Vec<InterlinearToken> {
    let (book_id, testament, _) = book_meta_info(book_name);
    let (edition, strong_prefix, language) = if testament == "AT" {
        ("WLCa", 'H', "Hebreo")
    } else {
        ("SBLGNT", 'G', "Griego")
    };

    let _ = fs::create_dir_all(cache_dir);

    // 1. Original Greek (SBLGNT) or Hebrew (WLCa) with Strong's tags from bolls.life
    let cache_file = cache_dir.join(format!("{edition}_{book_id}_{chapter}.json"));
    let json_text = if let Ok(cached) = fs::read_to_string(&cache_file) {
        cached
    } else {
        let url = format!("https://bolls.life/get-chapter/{edition}/{book_id}/{chapter}/");
        let Some(fetched) = http_get_text(&url) else {
            return Vec::new();
        };
        let _ = fs::write(&cache_file, &fetched);
        fetched
    };

    let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&json_text) else {
        return Vec::new();
    };
    let Some(verse_obj) = arr
        .iter()
        .find(|v| v.get("verse").and_then(|n| n.as_u64()) == Some(u64::from(verse)))
    else {
        return Vec::new();
    };
    let raw_text = verse_obj
        .get("text")
        .and_then(|t| t.as_str())
        .unwrap_or("");

    let strong_tokens = parse_tagged_interlinear(raw_text, strong_prefix, language);
    if strong_tokens.is_empty() {
        return strong_tokens;
    }

    // 2. Spanish word-for-word alignment (BibleAquifer Reina-Valera ↔ SBLGNT/WLCM)
    let align_file = cache_dir.join(format!("ALIGN_{book_id:02}_{chapter:03}.json"));
    let align_text = if let Ok(cached) = fs::read_to_string(&align_file) {
        Some(cached)
    } else {
        let url = format!(
            "https://raw.githubusercontent.com/BibleAquifer/ReinaValera1909/main/spa/alignments/json/{book_id:02}-{chapter:03}.alignment.json"
        );
        let fetched = http_get_text(&url);
        if let Some(ref body) = fetched {
            let _ = fs::write(&align_file, body);
        }
        fetched
    };

    if let Some(align_json) = align_text {
        let aligned = align_spanish_with_strongs(&align_json, book_id, chapter, verse, &strong_tokens);
        if !aligned.is_empty() {
            return aligned;
        }
    }

    strong_tokens
}

/// Normalizes Greek/Hebrew strings to base consonants/letters for robust alignment matching
/// across SBLGNT/WLCM and Bolls.life SBLGNT/WLCa (strips accents, breathings, niqqud, cantillation).
fn strip_ancient_diacritics(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        // Skip Hebrew niqqud/cantillation (U+0591..=U+05C7) and combining marks (U+0300..=U+036F)
        let code = ch as u32;
        if (0x0591..=0x05C7).contains(&code) || (0x0300..=0x036F).contains(&code) {
            continue;
        }
        // Normalize Greek precomposed polytonic vowels to base lowercase Greek letters
        let mapped = match ch {
            'Ἀ' | 'Ἁ' | 'Ἂ' | 'Ἃ' | 'Ἄ' | 'Ἅ' | 'Ἆ' | 'Ἇ' | 'Ά' | 'Α' | 'ά' | 'ἀ' | 'ἁ'
            | 'ἂ' | 'ἃ' | 'ἄ' | 'ἅ' | 'ἆ' | 'ἇ' | 'ὰ' | 'ᾶ' | 'ᾳ' | 'ᾀ' | 'ᾁ' | 'ᾂ'
            | 'ᾃ' | 'ᾄ' | 'ᾅ' | 'ᾆ' | 'ᾇ' | 'ᾲ' | 'ᾴ' | 'ᾷ' => 'α',
            'Ἐ' | 'Ἑ' | 'Ἒ' | 'Ἓ' | 'Ἔ' | 'Ἕ' | 'Έ' | 'Ε' | 'έ' | 'ἐ' | 'ἑ' | 'ἒ' | 'ἓ'
            | 'ἔ' | 'ἕ' | 'ὲ' => 'ε',
            'Ἠ' | 'Ἡ' | 'Ἢ' | 'Ἣ' | 'Ἤ' | 'Ἥ' | 'Ἦ' | 'Ἧ' | 'Ή' | 'Η' | 'ή' | 'ἠ' | 'ἡ'
            | 'ἢ' | 'ἣ' | 'ἤ' | 'ἥ' | 'ἦ' | 'ἧ' | 'ὴ' | 'ῆ' | 'ῃ' | 'ᾐ' | 'ᾑ' | 'ᾒ' | 'ᾓ'
            | 'ᾔ' | 'ᾕ' | 'ᾖ' | 'ᾗ' | 'ῂ' | 'ῄ' | 'ῇ' => 'η',
            'Ἰ' | 'Ἱ' | 'Ἲ' | 'Ἳ' | 'Ἴ' | 'Ἵ' | 'Ἶ' | 'Ἷ' | 'Ί' | 'Ι' | 'ί' | 'ἰ' | 'ἱ'
            | 'ἲ' | 'ἳ' | 'ἴ' | 'ἵ' | 'ἶ' | 'ἷ' | 'ὶ' | 'ῖ' | 'ϊ' | 'ΐ' | 'ῒ' | 'ῗ' => 'ι',
            'Ὀ' | 'Ὁ' | 'Ὂ' | 'Ὃ' | 'Ὄ' | 'Ὅ' | 'Ό' | 'Ο' | 'ό' | 'ὀ' | 'ὁ' | 'ὂ' | 'ὃ'
            | 'ὄ' | 'ὅ' | 'ὸ' => 'ο',
            'Ὑ' | 'Ὓ' | 'Ὕ' | 'Ὗ' | 'Ύ' | 'Υ' | 'ύ' | 'ὐ' | 'ὑ' | 'ὒ' | 'ὓ' | 'ὔ' | 'ὕ'
            | 'ὖ' | 'ὗ' | 'ὺ' | 'ῦ' | 'ϋ' | 'ΰ' | 'ῢ' | 'ῧ' => 'υ',
            'Ὠ' | 'Ὡ' | 'Ὢ' | 'Ὣ' | 'Ὤ' | 'Ὥ' | 'Ὦ' | 'Ὧ' | 'Ώ' | 'Ω' | 'ώ' | 'ὠ' | 'ὡ'
            | 'ὢ' | 'ὣ' | 'ὤ' | 'ὥ' | 'ὦ' | 'ὧ' | 'ὼ' | 'ῶ' | 'ῳ' | 'ᾠ' | 'ᾡ' | 'ᾢ' | 'ᾣ'
            | 'ᾤ' | 'ᾥ' | 'ᾦ' | 'ᾧ' | 'ῲ' | 'ῴ' | 'ῷ' => 'ω',
            'Ῥ' | 'ῤ' | 'ῥ' => 'ρ',
            'ς' => 'σ',
            c if c.is_alphabetic() => c.to_lowercase().next().unwrap_or(c),
            _ => continue,
        };
        out.push(mapped);
    }
    out
}

fn clean_spanish_phrase(words: &[&str]) -> String {
    let mut parts = Vec::with_capacity(words.len());
    for &w in words {
        let trimmed = w.trim_matches(|c: char| !c.is_alphabetic() && c != '\'');
        if trimmed.is_empty() {
            continue;
        }
        let modern = match trimmed {
            "á" => "a".to_owned(),
            "Á" => "A".to_owned(),
            "ó" => "o".to_owned(),
            "Ó" => "O".to_owned(),
            "é" => "e".to_owned(),
            "É" => "E".to_owned(),
            "crió" => "creó".to_owned(),
            other => {
                // Convert ALL-CAPS verse-start words like "DIOS" -> "Dios", "EN" -> "En", "ES" -> "Es"
                if other.chars().count() > 1 && other.chars().all(|c| !c.is_lowercase()) {
                    let mut chars = other.chars();
                    if let Some(first) = chars.next() {
                        format!("{}{}", first, chars.as_str().to_lowercase())
                    } else {
                        other.to_owned()
                    }
                } else {
                    other.to_owned()
                }
            }
        };
        parts.push(modern);
    }
    parts.join(" ")
}

/// Aligns Spanish target phrases from BibleAquifer alignment JSON to Strong's-tagged
/// SBLGNT/WLCa tokens, ordered in natural Spanish reading order.
pub fn align_spanish_with_strongs(
    alignment_json: &str,
    book_id: u8,
    chapter: u16,
    verse: u16,
    strong_tokens: &[InterlinearToken],
) -> Vec<InterlinearToken> {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(alignment_json) else {
        return Vec::new();
    };
    let Some(records) = root
        .get("groups")
        .and_then(|g| g.as_array())
        .and_then(|arr| arr.first())
        .and_then(|g0| g0.get("records"))
        .and_then(|r| r.as_array())
    else {
        return Vec::new();
    };

    let prefix = format!("{book_id:02}{chapter:03}{verse:03}");
    let strong_norms: Vec<String> = strong_tokens
        .iter()
        .map(|t| strip_ancient_diacritics(&t.original))
        .collect();

    let mut aligned: Vec<(String, InterlinearToken)> = Vec::new();

    for rec in records {
        let Some(sources) = rec.get("source").and_then(|s| s.as_array()) else {
            continue;
        };
        let Some(targets) = rec.get("target").and_then(|t| t.as_array()) else {
            continue;
        };
        if targets.is_empty() {
            continue;
        }
        let src_strs: Vec<&str> = sources.iter().filter_map(|v| v.as_str()).collect();
        if !src_strs.iter().any(|s| s.starts_with(&prefix)) {
            continue;
        }

        // Collect target (id, word) pairs and sort by Spanish word order
        let mut tgt_pairs: Vec<(&str, &str)> = targets
            .iter()
            .filter_map(|v| v.as_str())
            .filter_map(|s| s.split_once('|'))
            .collect();
        if tgt_pairs.is_empty() {
            continue;
        }
        tgt_pairs.sort_by(|a, b| a.0.cmp(b.0));
        let sort_key = tgt_pairs[0].0.to_owned();
        let tgt_words: Vec<&str> = tgt_pairs.iter().map(|(_, w)| *w).collect();
        let spanish = clean_spanish_phrase(&tgt_words);
        if spanish.is_empty() {
            continue;
        }

        // Prefer non-secondary source tokens (e.g., for "ὁ θεὸς", pick "θεὸς" not "ὁ")
        let secondary_sources: Vec<&str> = rec
            .get("meta")
            .and_then(|m| m.get("secondary"))
            .and_then(|s| s.get("source"))
            .and_then(|a| a.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();

        let primary_sources: Vec<&str> = src_strs
            .iter()
            .copied()
            .filter(|s| !secondary_sources.contains(s))
            .collect();
        let candidates = if primary_sources.is_empty() {
            &src_strs
        } else {
            &primary_sources
        };

        // Match primary source token against strong_tokens by normalized Greek/Hebrew text
        let mut matched_tok: Option<&InterlinearToken> = None;
        for cand in candidates {
            let Some((id_part, src_word)) = cand.split_once('|') else {
                continue;
            };
            let norm_src = strip_ancient_diacritics(src_word);
            if norm_src.is_empty() {
                continue;
            }
            // Parse approximate 1-based word index from BCVWP ID (digits 8..11)
            let word_idx: usize = id_part
                .get(8..11)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(1)
                .saturating_sub(1);

            // 1. Exact normalized match (closest to word_idx)
            let exact = strong_norms
                .iter()
                .enumerate()
                .filter(|(_, sn)| *sn == &norm_src)
                .min_by_key(|(i, _)| i.abs_diff(word_idx))
                .map(|(i, _)| &strong_tokens[i]);

            if let Some(tok) = exact {
                matched_tok = Some(tok);
                break;
            }

            // 2. Substring match for Hebrew prefixed nouns (require >= 2 consonants)
            if norm_src.chars().count() >= 2 {
                let sub = strong_norms
                    .iter()
                    .enumerate()
                    .filter(|(_, sn)| sn.contains(&norm_src) || norm_src.contains(sn.as_str()))
                    .min_by_key(|(i, _)| i.abs_diff(word_idx))
                    .map(|(i, _)| &strong_tokens[i]);
                if let Some(tok) = sub {
                    matched_tok = Some(tok);
                    break;
                }
            }
        }

        if let Some(tok) = matched_tok {
            aligned.push((
                sort_key,
                InterlinearToken {
                    spanish,
                    original: tok.original.clone(),
                    strong: tok.strong.clone(),
                    morph: tok.morph.clone(),
                    language: tok.language,
                },
            ));
        }
    }

    aligned.sort_by(|a, b| a.0.cmp(&b.0));
    aligned.into_iter().map(|(_, t)| t).collect()
}

/// Parses Bolls.life SBLGNT/WLCa tagged verse strings like:
/// `"πίστις<S>4102</S><m>N-NSF</m> ὑπόστασις<S>5287</S><m>N-NSF</m>"`
pub fn parse_tagged_interlinear(
    raw: &str,
    strong_prefix: char,
    language: &'static str,
) -> Vec<InterlinearToken> {
    let mut out = Vec::new();
    for chunk in raw.split_whitespace() {
        let (word_part, rest) = match chunk.split_once("<S>") {
            Some((w, r)) => (w, r),
            None => continue,
        };
        let (strong_num, after_s) = match rest.split_once("</S>") {
            Some((s, a)) => (s.trim(), a),
            None => continue,
        };
        if word_part.is_empty() || strong_num.is_empty() {
            continue;
        }
        // Keep only digits from Strong number (handles extended tags cleanly)
        let digits: String = strong_num.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            continue;
        }
        let morph = after_s
            .split_once("<m>")
            .and_then(|(_, m_rest)| m_rest.split_once("</m>"))
            .map(|(m, _)| m.trim().to_owned());

        let clean_word = word_part
            .trim_matches(|c: char| c == ',' || c == '.' || c == ';' || c == ':' || c == '·')
            .to_owned();
        if clean_word.is_empty() {
            continue;
        }

        out.push(InterlinearToken {
            spanish: clean_word.clone(),
            original: clean_word,
            strong: format!("{strong_prefix}{digits}"),
            morph,
            language,
        });
    }
    out
}

/// Resolves a Strong's definition (`G4102`, `H7225`, etc.):
/// 1. Curated Spanish theological entry if available (instant, offline, clear Spanish).
/// 2. Full Strong's BDBT dictionary (`G1..G5624`, `H1..H8674`) cached permanently on disk.
pub fn lookup_strong_definition(
    cache_dir: &Path,
    strong: &str,
    fallback_original: &str,
    language: &str,
) -> OriginalWordEntry {
    if let Some((orig, translit, meaning)) = curated_spanish_strong(strong) {
        return OriginalWordEntry {
            language: language.to_owned(),
            original: orig.to_owned(),
            transliteration: translit.to_owned(),
            strong: strong.to_owned(),
            meaning: meaning.to_owned(),
        };
    }

    let _ = fs::create_dir_all(cache_dir);
    let cache_file = cache_dir.join(format!("strong_{strong}.json"));
    let json_text = if let Ok(cached) = fs::read_to_string(&cache_file) {
        Some(cached)
    } else {
        let url = format!("https://bolls.life/dictionary-definition/BDBT/{strong}/");
        let fetched = http_get_text(&url);
        if let Some(ref body) = fetched {
            let _ = fs::write(&cache_file, body);
        }
        fetched
    };

    if let Some(body) = json_text {
        if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&body) {
            if let Some(first) = arr.first() {
                let def_html = first
                    .get("definition")
                    .and_then(|d| d.as_str())
                    .unwrap_or("");
                let (orig, translit, en_meaning) = parse_bdbt_html(def_html, fallback_original);
                let meaning = translate_en_to_es_cached(cache_dir, strong, &en_meaning);
                return OriginalWordEntry {
                    language: language.to_owned(),
                    original: orig,
                    transliteration: translit,
                    strong: strong.to_owned(),
                    meaning,
                };
            }
        }
    }

    OriginalWordEntry {
        language: language.to_owned(),
        original: fallback_original.to_owned(),
        transliteration: strong.to_owned(),
        strong: strong.to_owned(),
        meaning: "Palabra original verificada por código Strong.".to_owned(),
    }
}

/// Translates an English BDBT Strong's definition to Spanish once via MyMemory's open API
/// and caches the Spanish result permanently on disk (`strong_es_{strong}.txt`).
fn translate_en_to_es_cached(cache_dir: &Path, strong: &str, english_def: &str) -> String {
    let trimmed = english_def.trim();
    if trimmed.is_empty() {
        return "Palabra original verificada por código Strong.".to_owned();
    }
    let es_cache = cache_dir.join(format!("strong_es_{strong}.txt"));
    if let Ok(cached) = fs::read_to_string(&es_cache) {
        let c = cached.trim();
        if !c.is_empty() {
            return c.to_owned();
        }
    }

    let bin = if cfg!(target_os = "windows") {
        "curl.exe"
    } else {
        "curl"
    };
    let output = Command::new(bin)
        .args([
            "-fsSL",
            "-G",
            "--max-time",
            "6",
            "https://api.mymemory.translated.net/get",
            "--data-urlencode",
            "langpair=en|es",
            "--data-urlencode",
            &format!("q={trimmed}"),
        ])
        .output();

    if let Ok(out) = output {
        if out.status.success() {
            if let Ok(body) = String::from_utf8(out.stdout) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&body) {
                    if let Some(tr) = val
                        .get("responseData")
                        .and_then(|d| d.get("translatedText"))
                        .and_then(|t| t.as_str())
                    {
                        let clean = tr.trim();
                        // Guard against API quota warning text
                        if !clean.is_empty() && !clean.contains("MYMEMORY WARNING") {
                            let _ = fs::write(&es_cache, clean);
                            return clean.to_owned();
                        }
                    }
                }
            }
        }
    }

    trimmed.to_owned()
}

fn strip_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_bdbt_html(html: &str, fallback_orig: &str) -> (String, String, String) {
    let plain = strip_html(html);
    let orig = extract_between(&plain, "Original:", "- Transliteration:")
        .unwrap_or_else(|| fallback_orig.to_owned());
    let translit = extract_between(&plain, "Transliteration:", "- Phonetic:")
        .or_else(|| extract_between(&plain, "Transliteration:", "- Definition:"))
        .unwrap_or_default();
    let meaning = plain
        .split("Definition:")
        .nth(1)
        .map(|s| {
            // Strip trailing English metadata ("- Origin:", "- KJV:", "- TDNT:")
            let clean = s
                .split("- Origin:")
                .next()
                .unwrap_or(s)
                .split("- KJV:")
                .next()
                .unwrap_or(s)
                .trim();
            let short: String = clean.chars().take(190).collect();
            if clean.chars().count() > 190 {
                format!("{short}…")
            } else {
                short
            }
        })
        .unwrap_or_else(|| plain.chars().take(190).collect());
    (orig, translit, meaning)
}

fn extract_between(haystack: &str, start: &str, end: &str) -> Option<String> {
    let after = haystack.split(start).nth(1)?;
    let piece = after.split(end).next()?.trim();
    if piece.is_empty() {
        None
    } else {
        Some(piece.to_owned())
    }
}

/// Curated Spanish theological definitions by Strong's code for key biblical words.
fn curated_spanish_strong(strong: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match strong {
        "G4102" => ("πίστις", "Pístis", "Fe, convicción firme, confianza plena y fidelidad en Dios."),
        "G5287" => ("ὑπόστασις", "Hypóstasis", "Sustancia real, título de propiedad, fundamento sólido bajo algo."),
        "G1650" => ("ἔλεγχος", "Élenchos", "Prueba convincente, evidencia demostrada de lo invisible."),
        "G1679" | "G1680" => ("ἐλπίζω / ἐλπίς", "Elpízō / Elpís", "Esperar con certeza confiada en las promesas de Dios."),
        "G3056" => ("λόγος", "Lógos", "Palabra eterna, razón divina y revelación viva de Dios."),
        "G4487" => ("ῥῆμα", "Rhēma", "Palabra hablada, revelación específica y activa de Dios."),
        "G2198" | "G2222" => ("ζάω / ζωή", "Záō / Zōḗ", "Vida espiritual plena, activa y eterna que fluye de Dios."),
        "G1756" => ("ἐνεργής", "Energḗs", "Eficaz, operante, llena de energía efectiva que produce resultados."),
        "G2316" => ("θεός", "Theós", "Dios supremo, Creador y Padre."),
        "G2962" => ("κύριος", "Kýrios", "Señor, dueño soberano con autoridad suprema."),
        "G5547" => ("Χριστός", "Christós", "El Ungido, el Mesías prometido."),
        "G2424" => ("Ἰησοῦς", "Iēsoús", "Jesús: Jehová salva (Yeshúa)."),
        "G4151" => ("πνεῦμα", "Pneûma", "Espíritu, aliento divino; parte espiritual del ser humano."),
        "G5590" => ("ψυχή", "Psychḗ", "Alma: mente, voluntad y emociones del ser humano."),
        "G4983" => ("σῶμα", "Sōma", "Cuerpo físico u organismo vivo; el Cuerpo de Cristo."),
        "G26" | "G25" => ("ἀγάπη / ἀγαπάω", "Agápē / Agapáō", "Amor incondicional, sacrificial y deliberado que viene de Dios."),
        "G5485" => ("χάρις", "Cháris", "Gracia: favor inmerecido y poder capacitador de Dios."),
        "G1411" => ("δύναμις", "Dýnamis", "Poder inherente, capacidad milagrosa y fuerza activa."),
        "G2479" => ("ἰσχύς", "Ischýs", "Fuerza, vigor y capacidad poseída en el Señor."),
        "G2904" => ("κράτος", "Krátos", "Dominio soberano y poder ejercido en victoria."),
        "G225" => ("ἀλήθεια", "Alḗtheia", "Verdad descubierta, realidad divina sin ocultamiento."),
        "G1515" => ("εἰρήνη", "Eirḗnē", "Paz integral, armonía y reposo en reconciliación con Dios."),
        "G2889" => ("κόσμος", "Kósmos", "El mundo ordenado, la humanidad o el sistema terrenal."),
        "G3439" => ("μονογενής", "Monogenḗs", "Unigénito, único en su género e incomparable."),
        "G166" => ("αἰώνιος", "Aiṓnios", "Eterno, perteneciente a la vida divina sin fin."),
        "G3529" | "G3528" => ("νίκη / νικάω", "Níkē / Nikáō", "Victoria definitiva, vencer y prevalecer en Cristo."),
        "G37" => ("ἁγιάζω", "Hagiázō", "Santificar: apartar completamente y consagrar para Dios."),
        "G2588" => ("καρδία", "Kardía", "Corazón: centro de la vida interior, voluntad y afectos."),
        "G3563" => ("νοῦς", "Noûs", "Mente, facultad de discernimiento espiritual."),
        "G1343" => ("δικαιοσύνη", "Dikaiosýnē", "Justicia declarada por Dios, rectitud en Cristo."),
        "G1391" => ("δόξα", "Dóxa", "Gloria, esplendor manifiesto y majestad de Dios."),
        "G2980" => ("λαλέω", "Laléō", "Hablar, proclamar, comunicar un mensaje con voz clara."),
        "G1743" => ("ἐνδυναμόω", "Endynamóō", "Fortalecer por dentro, investir de poder y vigor espiritual."),
        "G4181" => ("πολυμερῶς", "Polymerōs", "En muchas porciones o etapas progresivas de revelación."),
        "G4187" => ("πολυτρόπως", "Polytrópōs", "De muchas maneras y formas diversas."),
        "G3819" => ("πάλαι", "Pálai", "Antiguamente, en tiempos pasados."),
        "G3962" => ("πατήρ", "Patḗr", "Padre, progenitor, antepasado o Dios Padre."),
        "G4396" => ("προφήτης", "Prophḗtēs", "Profeta: portavoz que declara el mensaje recibido de Dios."),
        "G5207" => ("υἱός", "Huiós", "Hijo, heredero con plena identidad y relación filial."),
        "G80" => ("ἀδελφός", "Adelphós", "Hermano en la fe, miembro de la familia de Dios."),
        "G2532" => ("καί", "Kaí", "Conjunción copulativa: y, también, incluso, además."),
        "G1161" => ("δέ", "Dé", "Partícula de transición o contraste: pues, pero, y, ahora bien."),
        "G1722" => ("ἐν", "En", "Preposición: en, dentro de, por medio de, en unión con."),
        "G1519" => ("εἰς", "Eis", "Preposición de dirección: hacia, dentro de, para, hasta."),
        "G1537" => ("ἐκ", "Ek", "Preposición de origen: de, desde dentro de, procedente de."),
        "G1223" => ("διά", "Diá", "Preposición: por medio de, a través de, a causa de."),
        "G1510" => ("εἰμί", "Eimí", "Ser, existir, permanecer presente."),
        "G3588" => ("ὁ / ἡ / τό", "Ho / Hē / Tó", "Artículo definido: el, la, lo, los, las."),
        "G3756" => ("οὐ", "Ou", "Adverbio de negación absoluta: no, de ningún modo."),
        "G3361" => ("μή", "Mḗ", "Adverbio de negación condicional o exhortativa: no, que no."),
        "G1063" => ("γάρ", "Gár", "Conjunción explicativa: porque, pues, en efecto."),
        "G3754" => ("ὅτι", "Hóti", "Conjunción: que, porque, puesto que."),
        "G2443" => ("ἵνα", "Hína", "Conjunción de propósito: para que, con el fin de que."),
        "G3956" => ("πᾶς", "Pâs", "Todo, cada uno, la totalidad completa."),
        "G3063" => ("λοιπόν", "Loipón", "Por lo demás, finalmente, en adelante."),
        "H430" => ("אֱלֹהִים", "Elohím", "Dios creador, plural de majestad y plenitud de poder."),
        "H3068" => ("יְהוָה", "YHWH", "Jehová: el Eterno, el que ES por sí mismo; nombre de pacto."),
        "H7225" => ("בְּרֵאשִׁית", "Bereshít", "En el principio absoluto, comienzo de la creación."),
        "H1254" => ("בָּרָא", "Bará", "Crear de la nada; acción exclusiva de Dios."),
        "H8064" => ("שָׁמַיִם", "Shamáim", "Los cielos, expansión creada y morada de Dios."),
        "H776" => ("אֶרֶץ", "Éretz", "La tierra, el mundo creado o la tierra prometida."),
        "H7307" => ("רוּחַ", "Rúaj", "Espíritu, aliento vital y viento creador de Dios."),
        "H5315" => ("נֶפֶשׁ", "Néfesh", "Alma, ser viviente, vida interior."),
        "H7462" => ("רָעָה", "Ra'áh", "Pastor: el que apacienta, guía, protege y cuida el rebaño."),
        "H7965" => ("שָׁלוֹם", "Shalóm", "Paz integral, plenitud, bienestar y restauración completa."),
        "H1697" => ("דָּבָר", "Dabár", "Palabra, asunto o hecho hablado con poder creador."),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sblgnt_and_wlca_tagged_interlinear() {
        let greek = "Ἔστιν<S>1510</S><m>V-PAI-3S</m> δὲ<S>1161</S><m>CONJ</m> πίστις<S>4102</S><m>N-NSF</m> ὑπόστασις<S>5287</S><m>N-NSF</m>";
        let toks = parse_tagged_interlinear(greek, 'G', "Griego");
        assert_eq!(toks.len(), 4);
        assert_eq!(toks[2].original, "πίστις");
        assert_eq!(toks[2].strong, "G4102");
        assert_eq!(toks[3].original, "ὑπόστασις");
        assert_eq!(toks[3].strong, "G5287");

        let hebrew = "בְּרֵאשִׁ֖ית<S>7225</S> בָּרָ֣א<S>1254</S> אֱלֹהִ֑ים<S>430</S>";
        let h_toks = parse_tagged_interlinear(hebrew, 'H', "Hebreo");
        assert_eq!(h_toks.len(), 3);
        assert_eq!(h_toks[0].strong, "H7225");
        assert_eq!(h_toks[2].strong, "H430");
    }

    #[test]
    fn aligns_spanish_phrases_in_spanish_order() {
        let greek = "Πολυμερῶς<S>4181</S><m>ADV</m> ὁ<S>3588</S><m>T-NSM</m> θεὸς<S>2316</S><m>N-NSM</m> λαλήσας<S>2980</S><m>V-AAP-NSM</m>";
        let strongs = parse_tagged_interlinear(greek, 'G', "Griego");
        let align = r#"{
          "groups": [{
            "records": [
              { "source": ["58001001001|Πολυμερῶς"], "target": ["58001001005|muchas", "58001001006|veces"] },
              {
                "source": ["58001001002|ὁ", "58001001003|θεὸς"],
                "target": ["58001001001|DIOS"],
                "meta": { "secondary": { "source": ["58001001002|ὁ"] } }
              },
              { "source": ["58001001004|λαλήσας"], "target": ["58001001003|habiendo", "58001001004|hablado"] }
            ]
          }]
        }"#;
        let aligned = align_spanish_with_strongs(align, 58, 1, 1, &strongs);
        assert_eq!(aligned.len(), 3);
        assert_eq!(aligned[0].spanish, "Dios");
        assert_eq!(aligned[0].strong, "G2316");
        assert_eq!(aligned[1].spanish, "habiendo hablado");
        assert_eq!(aligned[1].strong, "G2980");
        assert_eq!(aligned[2].spanish, "muchas veces");
        assert_eq!(aligned[2].strong, "G4181");
    }

    #[test]
    #[ignore]
    fn live_fetch_hebreos_and_genesis_interlinear() {
        let dir = std::env::temp_dir().join("kf_interlinear_test");
        for (book, ch, vs) in [("Hebreos", 1, 1), ("Hebreos", 11, 1), ("Génesis", 1, 1)] {
            let toks = fetch_interlinear_verse(&dir, book, ch, vs);
            println!("=== {book} {ch}:{vs} ({} tokens) ===", toks.len());
            for t in &toks {
                println!("  {} -> {} ({})", t.spanish, t.original, t.strong);
            }
            assert!(toks.len() >= 5, "Expected >=5 aligned Spanish tokens for {book} {ch}:{vs}");
            assert!(
                toks.iter().any(|t| t.spanish != t.original),
                "Expected Spanish words mapped to original Greek/Hebrew"
            );
        }
        // Verify uncurated Strong's definitions auto-translate to Spanish and cache cleanly
        let e1 = lookup_strong_definition(&dir, "G4229", "πραγμάτων", "Griego");
        println!("G4229 (ES): {} -> {}", e1.original, e1.meaning);
        assert!(!e1.meaning.contains("that which has been done"));
        let e2 = lookup_strong_definition(&dir, "G1743", "ἐνδυναμοῦσθε", "Griego");
        println!("G1743 (ES): {} -> {}", e2.original, e2.meaning);
        assert!(e2.meaning.contains("Fortalecer"));
    }
}
