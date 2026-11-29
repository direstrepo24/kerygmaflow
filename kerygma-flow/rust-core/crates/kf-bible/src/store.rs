use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use fst::{IntoStreamer, Map, Streamer};
use memmap2::Mmap;

use crate::error::BibleError;
use crate::format::{
    ArchivedBibleArchive, ArchivedBookMeta, ArchivedPericope, ArchivedVerseRecord, KfbHeader,
    KFB_HEADER_SIZE, KFB_VERSION,
};
use crate::normalize::normalize_spanish;
use crate::parser::ParsedReference;

/// Zero-copy view into a slice of an `Arc<Mmap>`, allowing `fst::Map` to read directly
/// from memory-mapped pages without copying bytes into the heap.
struct MmapSlice {
    mmap: Arc<Mmap>,
    start: usize,
    end: usize,
}

impl AsRef<[u8]> for MmapSlice {
    #[inline]
    fn as_ref(&self) -> &[u8] {
        &self.mmap[self.start..self.end]
    }
}

/// Zero-copy memory-mapped `.kfb` Bible store.
pub struct BibleStore {
    mmap: Arc<Mmap>,
    rkyv_end: usize,
    fst_index: Map<MmapSlice>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerseSuggestion {
    pub start_id: u32,
    pub end_id: u32,
    pub reference_label: String,
    pub preview_text: String,
    pub in_sermon: bool,
}

impl BibleStore {
    /// Opens and validates a `.kfb` binary file using `memmap2` + `rkyv::access`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, BibleError> {
        let file = File::open(path)?;
        // SAFETY: `.kfb` files are immutable compiled binary assets.
        let mmap = Arc::new(unsafe { Mmap::map(&file)? });

        let header = KfbHeader::from_bytes(&mmap)
            .ok_or(BibleError::InvalidHeader("missing KFB1 magic or truncated"))?;
        if header.version != KFB_VERSION {
            return Err(BibleError::InvalidHeader("unsupported .kfb version"));
        }

        let rkyv_end = KFB_HEADER_SIZE
            .checked_add(header.rkyv_len as usize)
            .ok_or(BibleError::InvalidHeader("rkyv length overflow"))?;
        let fst_start = header.fst_offset as usize;
        let fst_end = fst_start
            .checked_add(header.fst_len as usize)
            .ok_or(BibleError::InvalidHeader("fst length overflow"))?;

        if rkyv_end > mmap.len() || fst_end > mmap.len() || fst_start < rkyv_end {
            return Err(BibleError::InvalidHeader("payload bounds exceed file size"));
        }

        // Validate rkyv bytes once on open so subsequent accesses are guaranteed safe & zero-copy.
        rkyv::access::<ArchivedBibleArchive, rkyv::rancor::Error>(&mmap[KFB_HEADER_SIZE..rkyv_end])
            .map_err(|e| BibleError::ArchiveValidation(e.to_string()))?;

        let fst_index = Map::new(MmapSlice {
            mmap: Arc::clone(&mmap),
            start: fst_start,
            end: fst_end,
        })?;

        Ok(Self {
            mmap,
            rkyv_end,
            fst_index,
        })
    }

    /// Returns the zero-copy archived root structure directly from the mapped file.
    #[inline]
    pub fn archive(&self) -> &ArchivedBibleArchive {
        // SAFETY: validated during `BibleStore::open`.
        unsafe { rkyv::access_unchecked::<ArchivedBibleArchive>(&self.mmap[KFB_HEADER_SIZE..self.rkyv_end]) }
    }

    #[inline]
    pub fn translation(&self) -> &str {
        self.archive().translation.as_str()
    }

    #[inline]
    pub fn verse_count(&self) -> usize {
        self.archive().verses.len()
    }

    #[inline]
    pub fn verse(&self, verse_id: u32) -> Option<&ArchivedVerseRecord> {
        self.archive().verses.get(verse_id as usize)
    }

    /// O(1) zero-copy slice of contiguous verses `[start_id..=end_id]`.
    pub fn passage_slice(
        &self,
        start_id: u32,
        end_id: u32,
    ) -> Result<&[ArchivedVerseRecord], BibleError> {
        let verses = self.archive().verses.as_slice();
        let s = start_id as usize;
        let e = end_id as usize;
        if s > e || e >= verses.len() {
            return Err(BibleError::RangeOutOfBounds { start_id, end_id });
        }
        Ok(&verses[s..=e])
    }

    /// O(1) lookup of a pericope by ID.
    pub fn pericope(&self, pericope_id: u32) -> Option<&ArchivedPericope> {
        self.archive()
            .pericopes
            .binary_search_by_key(&pericope_id, |p| p.id.to_native())
            .ok()
            .map(|idx| &self.archive().pericopes[idx])
    }

    /// O(1) CSR lookup of cross-reference target verse IDs for a given `verse_id`.
    pub fn cross_references(&self, verse_id: u32) -> Vec<u32> {
        let arch = self.archive();
        let idx = verse_id as usize;
        if idx + 1 >= arch.cross_ref_offsets.len() {
            return Vec::new();
        }
        let start = arch.cross_ref_offsets[idx].to_native() as usize;
        let end = arch.cross_ref_offsets[idx + 1].to_native() as usize;
        arch.cross_ref_targets[start..end]
            .iter()
            .map(|v| v.to_native())
            .collect()
    }

    /// O(log N) lookup of a single verse ID by `(book_id, chapter, verse)`.
    pub fn find_verse_id(&self, book_id: u8, chapter: u16, verse: u16) -> Option<u32> {
        let verses = self.archive().verses.as_slice();
        verses
            .binary_search_by_key(&(book_id, chapter, verse), |v| {
                (v.book_id, v.chapter.to_native(), v.verse.to_native())
            })
            .ok()
            .map(|idx| verses[idx].id.to_native())
    }

    /// Resolves a parsed Spanish scripture reference or range into `(start_id, end_id)`.
    pub fn resolve_reference(&self, parsed: &ParsedReference) -> Result<(u32, u32), BibleError> {
        let start_id = self
            .find_verse_id(parsed.book_id, parsed.chapter, parsed.start_verse)
            .ok_or(BibleError::ReferenceNotFound)?;
        let end_verse = parsed.end_verse.unwrap_or(parsed.start_verse);
        let end_id = self
            .find_verse_id(parsed.book_id, parsed.chapter, end_verse)
            .ok_or(BibleError::ReferenceNotFound)?;
        if start_id > end_id {
            return Err(BibleError::RangeOutOfBounds { start_id, end_id });
        }
        Ok((start_id, end_id))
    }

    /// Exact lexical search via zero-copy `fst::Map`, returning matching `verse_id`s.
    pub fn search_term(&self, term: &str) -> Vec<u32> {
        let norm = normalize_spanish(term);
        if norm.is_empty() {
            return Vec::new();
        }
        let Some(term_idx) = self.fst_index.get(norm.as_bytes()) else {
            return Vec::new();
        };
        self.posting_list(term_idx as usize)
    }

    /// Prefix lexical search via `fst::Map::range()`, returning matching `(term, verse_ids)`.
    pub fn search_prefix(&self, prefix: &str, max_terms: usize) -> Vec<(String, Vec<u32>)> {
        let norm = normalize_spanish(prefix);
        if norm.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        let mut stream = self.fst_index.range().ge(norm.as_bytes()).into_stream();
        while let Some((key, term_idx)) = stream.next() {
            if !key.starts_with(norm.as_bytes()) {
                break;
            }
            if let Ok(term) = std::str::from_utf8(key) {
                results.push((term.to_string(), self.posting_list(term_idx as usize)));
                if results.len() >= max_terms {
                    break;
                }
            }
        }
        results
    }

    /// Zero-copy FST TF-IDF + synonym + prefix-stem + proximity reranker across the whole Bible.
    pub fn find_best_lexical_match(&self, tokens: &[String]) -> Option<(u32, usize)> {
        self.find_best_lexical_match_in_scope(tokens, None)
    }

    /// Zero-copy FST TF-IDF + synonym + prefix-stem + proximity reranker optionally restricted
    /// to a sermon's CSR subgraph (`scope: Some(&BTreeSet<u32>)`).
    ///
    /// Filtering to the sermon's CSR subgraph narrows 31,102 verses down to the verses/pericopes/
    /// cross-references relevant to the loaded presentation, dramatically improving precision and speed.
    pub fn find_best_lexical_match_in_scope(
        &self,
        tokens: &[String],
        scope: Option<&std::collections::BTreeSet<u32>>,
    ) -> Option<(u32, usize)> {
        self.retrieve_top_candidates_in_scope(tokens, scope, 1)
            .into_iter()
            .next()
            .map(|(vid, hits, _)| (vid, hits))
    }

    /// Returns the top-K `(verse_id, distinct_term_hits, final_score)` candidates ranked by
    /// FST TF-IDF + biblical synonyms + prefix-stem + phrase proximity/order.
    /// Used both for deterministic <1ms Graph-RAG resolution and to ground Gemma 3 1B reranking.
    pub fn retrieve_top_candidates_in_scope(
        &self,
        tokens: &[String],
        scope: Option<&std::collections::BTreeSet<u32>>,
        top_k: usize,
    ) -> Vec<(u32, usize, f32)> {
        const STOPWORDS: &[&str] = &[
            "para", "como", "pero", "todo", "toda", "todos", "todas", "porque", "sobre", "este",
            "esta", "estos", "estas", "entre", "cuando", "donde", "quien", "cual", "tambien",
            "sino", "mas", "ellos", "ellas", "nosotros", "vosotros", "nuestro", "vuestro",
            "dijo", "dice", "hace", "eran", "fueron", "haber", "tiene", "tienen", "vamos",
            "escritura", "biblia", "tanto", "entonces", "desde", "hasta", "aqui",
            "alli", "sera", "estaba", "estaban", "habia", "hacer", "leamos", "abramos", "veamos",
            "miren", "recordemos", "busquemos", "escrito", "cosa", "cosas",
            "somos", "estamos", "tenemos", "podemos", "debemos", "sabemos", "queremos",
            "estoy", "eres", "tengo", "puede", "hizo", "dicho", "habla", "hablar", "claro",
            "aqui", "alla", "siempre", "nunca", "ahora", "despues", "antes",
        ];
        const SHORT_BIBLICAL: &[&str] = &[
            "amo", "luz", "paz", "rey", "ley", "voz", "pan", "sed", "dio", "ira", "mal", "ojo",
            "pie", "mar", "sol", "fe", "pies", "bien",
        ];
        // Cross-translation Spanish biblical synonym table (NVI / RVR1960 <-> RV1909)
        const SYNONYMS: &[(&str, &[&str])] = &[
            ("amor", &["caridad"]),
            ("caridad", &["amor"]),
            ("paciente", &["sufrida", "sufrido", "paciencia"]),
            ("sufrido", &["sufrida", "paciente"]),
            ("sufrida", &["sufrido", "paciente"]),
            ("bondadoso", &["benigna", "benigno"]),
            ("bondadosa", &["benigna", "benigno"]),
            ("benigno", &["benigna", "bondadoso"]),
            ("creo", &["crio"]),
            ("crio", &["creo"]),
            ("miedo", &["temere", "temas", "temor"]),
            ("temas", &["temere", "temor"]),
            ("angustia", &["afanosos", "angustiadores"]),
            ("fortalece", &["esfuerzo", "fortaleza"]),
            ("camino", &["sendas"]),
            ("ayudan", &["ayudan", "obran"]),
            ("senor", &["jehova"]),
            ("jehova", &["senor"]),
            ("esfuerzate", &["esfuerces", "esfuerzate"]),
            ("valiente", &["valiente", "esfuerces"]),
        ];

        let mut seen = std::collections::BTreeSet::new();
        let mut query_terms: Vec<String> = Vec::new();
        for tok in tokens {
            let is_short_key = SHORT_BIBLICAL.contains(&tok.as_str());
            if (!is_short_key && tok.len() < 4)
                || STOPWORDS.contains(&tok.as_str())
                || !seen.insert(tok.as_str())
            {
                continue;
            }
            query_terms.push(tok.clone());
        }

        if query_terms.len() < 2 {
            return Vec::new();
        }

        let total_verses = (self.verse_count().max(1)) as f32;
        // Map: verse_id -> (distinct_query_term_hits, tf_idf_score)
        let mut scores: std::collections::BTreeMap<u32, (usize, f32)> =
            std::collections::BTreeMap::new();

        for qterm in &query_terms {
            // Collect all candidate verse_ids matching this query term (exact + synonyms + stem)
            let mut matched_verses = std::collections::BTreeSet::new();

            for vid in self.search_term(qterm) {
                matched_verses.insert(vid);
            }

            // Spanish STT phonetic fallback (betacismo B <-> V): e.g. Whisper hears "viva" as "biba"
            if matched_verses.is_empty() && (qterm.contains('b') || qterm.contains('v')) {
                let swapped_v: String = qterm.replace('b', "v");
                if swapped_v != *qterm {
                    for vid in self.search_term(&swapped_v) {
                        matched_verses.insert(vid);
                    }
                }
                if matched_verses.is_empty() {
                    let swapped_b: String = qterm.replace('v', "b");
                    if swapped_b != *qterm {
                        for vid in self.search_term(&swapped_b) {
                            matched_verses.insert(vid);
                        }
                    }
                }
            }

            // Expand biblical synonyms
            for &(key, syns) in SYNONYMS {
                if key == qterm.as_str() {
                    for &syn in syns {
                        for vid in self.search_term(syn) {
                            matched_verses.insert(vid);
                        }
                    }
                }
            }

            // Lightweight prefix stem for >= 6-char words (e.g. "sufrido" -> "sufrid" -> "sufrida")
            if qterm.len() >= 6 {
                let stem = strip_spanish_ending(qterm);
                if stem.len() >= 5 && stem != qterm.as_str() {
                    for (_term, vids) in self.search_prefix(stem, 6) {
                        for vid in vids {
                            matched_verses.insert(vid);
                        }
                    }
                }
            }

            if let Some(allowed) = scope {
                matched_verses.retain(|vid| allowed.contains(vid));
            }

            if matched_verses.is_empty() {
                continue;
            }

            let idf = (1.0 + total_verses / (matched_verses.len() as f32)).ln();
            for vid in matched_verses {
                let entry = scores.entry(vid).or_insert((0, 0.0));
                entry.0 += 1;
                entry.1 += idf;
            }
        }

        // For full 31k-verse global search, require strong lexical evidence so vague phrases
        // like "la escritura dice que somos..." NEVER project a random wrong verse.
        let (min_hits, min_score) = if scope.is_some() {
            (2usize, 2.2f32)
        } else if self.verse_count() > 500 {
            if query_terms.len() <= 2 {
                (2usize, 7.2f32)
            } else {
                (3usize, 6.0f32)
            }
        } else if query_terms.len() <= 4 {
            (2usize, 3.0f32)
        } else {
            (3usize, 3.0f32)
        };
        let mut candidates: Vec<(u32, usize, f32)> = scores
            .into_iter()
            .filter(|&(_, (hits, score))| hits >= min_hits && score >= min_score)
            .map(|(vid, (hits, score))| (vid, hits, score))
            .collect();

        if candidates.is_empty() {
            return Vec::new();
        }

        // Take top-24 by (hits, idf) and rerank using exact phrase proximity & order inside the verse.
        candidates.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal))
        });
        candidates.truncate(24);

        let mut ranked: Vec<(u32, usize, f32)> = Vec::with_capacity(candidates.len());
        for (vid, hits, idf_score) in candidates {
            let Some(vrec) = self.verse(vid) else {
                continue;
            };
            let v_tokens = crate::normalize::tokenize_spanish(vrec.text.as_str());
            let mut positions: Vec<usize> = Vec::new();
            let mut exact_hits = 0usize;
            for qterm in &query_terms {
                if v_tokens.iter().any(|vt| vt == qterm) {
                    exact_hits += 1;
                }
                if let Some(pos) = find_term_position(&v_tokens, qterm, SYNONYMS) {
                    positions.push(pos);
                }
            }

            // Proximity & order bonus: tighter span and monotonic order boost exact/paraphrased quotes.
            let mut bonus = (exact_hits as f32) * 0.8;
            if positions.len() >= 2 {
                let mut ordered_pairs = 0usize;
                for w in positions.windows(2) {
                    if w[1] > w[0] {
                        ordered_pairs += 1;
                        let gap = (w[1] - w[0]) as f32;
                        // Adjacent / near-adjacent words in order (e.g. "amó Dios al mundo") get strong boost!
                        bonus += 2.2 / (1.0 + (gap - 1.0) * 0.45);
                    }
                }
                if ordered_pairs + 1 == positions.len() {
                    bonus += 1.5;
                }
            }
            // Favor concise, high-density matches (normalized by verse length).
            let density = (hits as f32) / (v_tokens.len().max(6) as f32);
            let final_score = idf_score + bonus + density * 4.0;
            ranked.push((vid, hits, final_score));
        }

        ranked.sort_by(|a, b| {
            b.2.partial_cmp(&a.2)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.1.cmp(&a.1))
        });
        ranked.truncate(top_k.max(1));
        ranked
    }

    /// Two-tier autocomplete suggestions for the preacher console search bar:
    /// 1. Exact parsed citation (if query is already a valid reference).
    /// 2. Verses inside the active sermon's CSR subgraph (`in_sermon = true`) matching by book/ref/text.
    /// 3. Fallback similarity search across the full 31k-verse RVR1960 (`in_sermon = false`).
    pub fn suggest_verses(
        &self,
        query: &str,
        sermon_scope: &std::collections::BTreeSet<u32>,
        limit: usize,
    ) -> Vec<VerseSuggestion> {
        let limit = limit.max(1);
        let norm_q = normalize_spanish(query);
        let q_tokens: Vec<&str> = norm_q.split_whitespace().collect();
        let mut results: Vec<VerseSuggestion> = Vec::with_capacity(limit);
        let mut used_ranges: std::collections::BTreeSet<(u32, u32)> =
            std::collections::BTreeSet::new();

        let make_suggestion = |start_id: u32, end_id: u32, in_sermon: bool| -> Option<VerseSuggestion> {
            let first = self.verse(start_id)?;
            let book = self
                .book_meta(first.book_id)
                .map(|b| b.name.as_str())
                .unwrap_or("Escritura");
            let ch = first.chapter.to_native();
            let v1 = first.verse.to_native();
            let reference_label = if start_id == end_id {
                format!("{book} {ch}:{v1}")
            } else if let Some(last) = self.verse(end_id) {
                format!("{book} {ch}:{v1}-{}", last.verse.to_native())
            } else {
                format!("{book} {ch}:{v1}")
            };
            let preview_text = first.text.as_str().chars().take(110).collect();
            Some(VerseSuggestion {
                start_id,
                end_id,
                reference_label,
                preview_text,
                in_sermon,
            })
        };

        // Tier 1: Direct citation match ("Juan 3:16", "Efesios 1:22-23")
        if let Some(parsed) = crate::parser::parse_spanish_reference(query) {
            if let Ok((s, e)) = self.resolve_reference(&parsed) {
                let in_sermon = (s..=e).any(|id| sermon_scope.contains(&id));
                if let Some(sug) = make_suggestion(s, e, in_sermon) {
                    used_ranges.insert((s, e));
                    results.push(sug);
                }
            }
        }

        // Tier 1B: Book prefix + optional chapter ("efesios 6", "1 tes 5", "salmos 23", "juan")
        if !q_tokens.is_empty() && results.len() < limit {
            let mut matched_book_id: Option<u8> = None;
            let mut maybe_chapter: Option<u16> = None;

            // Check if last token is a chapter number (e.g. "efesios 6" or "1 tes 5")
            let book_part = if q_tokens.len() >= 2 {
                if let Some((ch, _)) = crate::parser::parse_spanish_number(&q_tokens[q_tokens.len() - 1..]) {
                    maybe_chapter = Some(ch);
                    q_tokens[..q_tokens.len() - 1].join(" ")
                } else {
                    norm_q.clone()
                }
            } else {
                norm_q.clone()
            };

            if book_part.len() >= 3 {
                for b in self.archive().books.as_slice() {
                    let b_norm = normalize_spanish(b.name.as_str());
                    if b_norm == book_part || b_norm.starts_with(&book_part) {
                        matched_book_id = Some(b.id);
                        break;
                    }
                }
            }

            if let Some(bid) = matched_book_id {
                if let Some(bmeta) = self.book_meta(bid) {
                    let start = bmeta.start_verse_id.to_native();
                    let count = bmeta.verse_count.to_native();
                    let end = start.saturating_add(count);

                    // First add verses from this book/chapter that are in `sermon_scope`
                    for &vid in sermon_scope {
                        if results.len() >= limit {
                            break;
                        }
                        if vid >= start && vid < end && !used_ranges.contains(&(vid, vid)) {
                            if let Some(v) = self.verse(vid) {
                                if maybe_chapter.map_or(true, |ch| v.chapter.to_native() == ch) {
                                    if let Some(sug) = make_suggestion(vid, vid, true) {
                                        used_ranges.insert((vid, vid));
                                        results.push(sug);
                                    }
                                }
                            }
                        }
                    }

                    // Then fill with verses from that chapter (or chapter 1)
                    let target_ch = maybe_chapter.unwrap_or(1);
                    for v_num in 1..=10u16 {
                        if results.len() >= limit {
                            break;
                        }
                        if let Some(vid) = self.find_verse_id(bid, target_ch, v_num) {
                            if !used_ranges.contains(&(vid, vid)) {
                                if let Some(sug) = make_suggestion(vid, vid, sermon_scope.contains(&vid)) {
                                    used_ranges.insert((vid, vid));
                                    results.push(sug);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Tier 2: Filter verses inside the loaded document/presentation subgraph first
        // Always reserve slots for Tier 3 (global RVR1960 search by words/themes) so searching
        // outside the PPTX ALWAYS shows sermon matches on top and full-Bible matches below.
        if !sermon_scope.is_empty() && results.len() < limit {
            const SEARCH_STOP: &[&str] = &[
                "el", "la", "los", "las", "un", "una", "unos", "unas", "de", "del", "al", "en",
                "con", "por", "para", "que", "es", "son", "se", "su", "sus", "mi", "tu", "lo",
                "le", "les", "me", "te", "nos", "no", "si", "ni", "o", "u", "y", "a", "e", "como",
                "pero", "mas", "este", "esta", "eso", "esa",
            ];
            let sig_tokens: Vec<&str> = q_tokens
                .iter()
                .copied()
                .filter(|t| t.len() >= 3 && !SEARCH_STOP.contains(t))
                .collect();
            let active_tokens: &[&str] = if sig_tokens.is_empty() {
                &q_tokens
            } else {
                &sig_tokens
            };

            let mut scored_scope: Vec<(u32, usize)> = Vec::new();
            for &vid in sermon_scope {
                if used_ranges.contains(&(vid, vid)) {
                    continue;
                }
                let Some(v) = self.verse(vid) else {
                    continue;
                };
                if active_tokens.is_empty() {
                    scored_scope.push((vid, 1));
                    continue;
                }
                let book = self
                    .book_meta(v.book_id)
                    .map(|b| b.name.as_str())
                    .unwrap_or("");
                let haystack = normalize_spanish(&format!(
                    "{book} {} {} {}",
                    v.chapter.to_native(),
                    v.verse.to_native(),
                    v.text.as_str()
                ));
                let hay_words: Vec<&str> = haystack.split_whitespace().collect();
                let mut hits = 0usize;
                for qt in active_tokens {
                    if hay_words.iter().any(|w| *w == *qt || w.starts_with(qt)) {
                        hits += 1;
                    }
                }
                if hits > 0 {
                    scored_scope.push((vid, hits));
                }
            }
            scored_scope.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let remaining = limit.saturating_sub(results.len());
            // When user typed a query, cap sermon matches to at most half the list (min 3) so
            // global RVR1960 results by words/themes ALWAYS appear below the presentation matches.
            let sermon_cap = if active_tokens.is_empty() {
                remaining
            } else {
                remaining.min((limit / 2).max(3))
            };
            for (vid, _) in scored_scope.into_iter().take(sermon_cap) {
                if let Some(sug) = make_suggestion(vid, vid, true) {
                    used_ranges.insert((vid, vid));
                    results.push(sug);
                }
            }
        }

        // Tier 3: Ranked similarity & theme search across the entire RVR1960 Bible
        if !q_tokens.is_empty() && results.len() < limit {
            let owned_tokens: Vec<String> = q_tokens.iter().map(|s| s.to_string()).collect();
            for (cand_vid, _, _) in self.retrieve_top_candidates_in_scope(&owned_tokens, None, 4) {
                if results.len() >= limit {
                    break;
                }
                if !used_ranges.contains(&(cand_vid, cand_vid)) {
                    if let Some(sug) =
                        make_suggestion(cand_vid, cand_vid, sermon_scope.contains(&cand_vid))
                    {
                        used_ranges.insert((cand_vid, cand_vid));
                        results.push(sug);
                    }
                }
            }

            // Multi-word / prefix ranked fallback (scores by how many query tokens match, rarest first)
            if results.len() < limit {
                let mut scores: std::collections::BTreeMap<u32, (usize, f32)> =
                    std::collections::BTreeMap::new();
                let total_v = (self.verse_count().max(1)) as f32;
                let usable: Vec<&str> = q_tokens.iter().copied().filter(|t| t.len() >= 3).collect();
                for qt in &usable {
                    let mut vids_for_tok = std::collections::BTreeSet::new();
                    for vid in self.search_term(qt) {
                        vids_for_tok.insert(vid);
                    }
                    if vids_for_tok.is_empty() && qt.len() >= 4 {
                        for (_term, vids) in self.search_prefix(qt, 4) {
                            for vid in vids {
                                vids_for_tok.insert(vid);
                            }
                        }
                    }
                    if vids_for_tok.is_empty() {
                        continue;
                    }
                    let idf = (1.0 + total_v / (vids_for_tok.len() as f32)).ln();
                    for vid in vids_for_tok {
                        let e = scores.entry(vid).or_insert((0, 0.0));
                        e.0 += 1;
                        e.1 += idf;
                    }
                }

                let mut ranked: Vec<(u32, usize, f32)> = scores
                    .into_iter()
                    .map(|(vid, (h, s))| (vid, h, s))
                    .collect();
                ranked.sort_by(|a, b| {
                    b.1.cmp(&a.1)
                        .then_with(|| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal))
                });

                for (vid, _, _) in ranked {
                    if results.len() >= limit {
                        break;
                    }
                    if used_ranges.contains(&(vid, vid)) {
                        continue;
                    }
                    if let Some(sug) = make_suggestion(vid, vid, sermon_scope.contains(&vid)) {
                        used_ranges.insert((vid, vid));
                        results.push(sug);
                    }
                }
            }
        }

        results
    }

    pub fn book_meta(&self, book_id: u8) -> Option<&ArchivedBookMeta> {
        self.archive()
            .books
            .binary_search_by_key(&book_id, |b| b.id)
            .ok()
            .map(|idx| &self.archive().books[idx])
    }

    fn posting_list(&self, term_idx: usize) -> Vec<u32> {
        let arch = self.archive();
        if term_idx + 1 >= arch.posting_offsets.len() {
            return Vec::new();
        }
        let start = arch.posting_offsets[term_idx].to_native() as usize;
        let end = arch.posting_offsets[term_idx + 1].to_native() as usize;
        arch.posting_verses[start..end]
            .iter()
            .map(|v| v.to_native())
            .collect()
    }
}

fn strip_spanish_ending(word: &str) -> &str {
    for suffix in ["os", "as", "es", "o", "a"] {
        if let Some(stem) = word.strip_suffix(suffix) {
            if stem.len() >= 5 {
                return stem;
            }
        }
    }
    word
}

fn find_term_position(
    verse_tokens: &[String],
    qterm: &str,
    synonyms: &[(&str, &[&str])],
) -> Option<usize> {
    if let Some(p) = verse_tokens.iter().position(|t| t == qterm) {
        return Some(p);
    }
    for &(key, syns) in synonyms {
        if key == qterm {
            for &syn in syns {
                if let Some(p) = verse_tokens.iter().position(|t| t == syn) {
                    return Some(p);
                }
            }
        }
    }
    if qterm.len() >= 6 {
        let stem = strip_spanish_ending(qterm);
        if stem.len() >= 5 {
            if let Some(p) = verse_tokens.iter().position(|t| t.starts_with(stem)) {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(test)]
mod full_bible_inference_tests {
    use std::path::PathBuf;
    use std::time::Instant;

    use super::*;
    use crate::normalize::tokenize_spanish;

    #[test]
    fn benchmarks_paraphrased_inference_against_full_31k_bible() {
        let home = std::env::var("HOME").unwrap_or_default();
        let full_kfb = PathBuf::from(home).join(".kerygmaflow/biblia_es.kfb");
        if !full_kfb.exists() {
            return;
        }
        let store = BibleStore::open(&full_kfb).unwrap();
        assert!(store.verse_count() > 30_000);

        // (spoken_phrase, expected_book_id, expected_chapter, expected_verse)
        let cases: &[(&str, u8, u16, u16)] = &[
            ("la escritura dice tanto amó Dios al mundo", 43, 3, 16),
            ("en la escritura el amor es paciente y es sufrido", 46, 13, 4),
            ("vamos a ver Jehová es mi pastor nada me faltará", 19, 23, 1),
            ("la palabra dice todo lo puedo en Cristo que me fortalece", 50, 4, 13),
            ("como está escrito en el principio creó Dios los cielos y la tierra", 1, 1, 1),
            ("la biblia dice todas las cosas ayudan a bien a los que aman a Dios", 45, 8, 28),
            ("en la escritura dice no temas porque yo estoy contigo no desmayes", 23, 41, 10),
            ("vamos a ver la paz de Dios que sobrepasa todo entendimiento", 50, 4, 7),
            ("en la escritura sometió todas las cosas bajo sus pies cabeza a la iglesia", 49, 1, 22),
        ];

        for &(phrase, exp_book, exp_ch, exp_v) in cases {
            let t0 = Instant::now();
            let toks = tokenize_spanish(phrase);
            let res = store.find_best_lexical_match(&toks);
            let elapsed_us = t0.elapsed().as_micros();

            let (vid, hits) = res.unwrap_or_else(|| panic!("No match for: {phrase}"));
            let v = store.verse(vid).unwrap();
            let book = store.book_meta(v.book_id).unwrap().name.as_str();
            println!(
                "[{elapsed_us:>5} µs] \"{phrase}\" -> {book} {}:{} (hits={hits}) | {}",
                v.chapter.to_native(),
                v.verse.to_native(),
                v.text.as_str()
            );
            assert_eq!(
                (v.book_id, v.chapter.to_native(), v.verse.to_native()),
                (exp_book, exp_ch, exp_v),
                "Wrong verse for \"{phrase}\": got {book} {}:{}",
                v.chapter.to_native(),
                v.verse.to_native()
            );
        }
    }
}
