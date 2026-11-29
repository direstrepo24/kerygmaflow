//! Monotonic forward word aligner for active scripture passages and continuous reading (`idx + 1`).

use kf_bible::normalize::tokenize_spanish;
use kf_bible::BibleStore;
use kf_domain::{VerseId, WordIndex};

/// Common Spanish function words and emphasis filler words excluded from standalone highlights.
const STOPWORDS: &[&str] = &[
    "a", "al", "con", "de", "del", "el", "en", "es", "la", "las", "le", "les", "lo", "los", "me",
    "mi", "mis", "no", "os", "para", "por", "que", "se", "si", "sin", "su", "sus", "te", "tu",
    "un", "una", "y", "o", "esta", "este", "esa", "ese", "alli", "aqui", "como", "muy",
    "observemos", "miremos", "miren", "fijense", "noten", "nota", "palabra", "palabras",
    "aparece", "importante", "importancia", "clave", "enfatizo", "subrayemos", "resaltemos",
    "destaquemos", "dice", "dios",
];

#[derive(Debug, Clone)]
pub struct PassageAligner {
    pub start_id: VerseId,
    pub end_id: VerseId,
    tokens: Vec<String>,
    cursor: usize,
    /// Optional curated keywords (normalized). When non-empty, highlighting prioritizes them.
    priority_keywords: Vec<String>,
}

impl PassageAligner {
    /// Builds an aligner over the zero-copy verse slice `[start_id..=end_id]`.
    pub fn from_store(
        store: &BibleStore,
        start_id: VerseId,
        end_id: VerseId,
        keywords: &[String],
    ) -> Option<Self> {
        let slice = store.passage_slice(start_id, end_id).ok()?;
        let mut tokens = Vec::new();
        for verse in slice {
            tokens.extend(tokenize_spanish(verse.text.as_str()));
        }
        let priority_keywords = keywords
            .iter()
            .flat_map(|k| tokenize_spanish(k))
            .collect();
        Some(Self {
            start_id,
            end_id,
            tokens,
            cursor: 0,
            priority_keywords,
        })
    }

    pub fn token_count(&self) -> usize {
        self.tokens.len()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Monotonically aligns spoken tokens against the active passage within a bounded lookahead.
    /// Returns all newly highlighted word indices (0-based) in order.
    pub fn align_chunk(&mut self, spoken_tokens: &[String]) -> Vec<WordIndex> {
        if self.tokens.is_empty() || spoken_tokens.is_empty() {
            return Vec::new();
        }

        const LOOKAHEAD: usize = 24;
        let mut highlights = Vec::new();

        for spoken in spoken_tokens {
            if spoken.len() < 3 || STOPWORDS.contains(&spoken.as_str()) {
                continue;
            }
            let search_end = (self.cursor + LOOKAHEAD).min(self.tokens.len());
            let found_abs = self.tokens[self.cursor..search_end]
                .iter()
                .position(|t| t == spoken)
                .map(|rel| self.cursor + rel)
                .or_else(|| {
                    // Fallback: allow preacher to repeat/emphasize an earlier phrase in the active passage.
                    self.tokens.iter().position(|t| t == spoken)
                });

            if let Some(abs_idx) = found_abs {
                if abs_idx >= self.cursor {
                    self.cursor = abs_idx + 1;
                }

                let should_emit = if self.priority_keywords.is_empty() {
                    true
                } else {
                    self.priority_keywords.iter().any(|k| k == spoken)
                };

                if should_emit && abs_idx <= u16::MAX as usize {
                    highlights.push(abs_idx as WordIndex);
                }
            }
        }

        highlights
    }

    /// Checks whether the preacher has moved past `end_id` into reading `end_id + 1` (same chapter).
    pub fn matches_next_verse(&self, store: &BibleStore, spoken_tokens: &[String]) -> Option<VerseId> {
        if spoken_tokens.is_empty() {
            return None;
        }
        let current_end = store.verse(self.end_id)?;
        let next_id = self.end_id.checked_add(1)?;
        let next_verse = store.verse(next_id)?;

        // Continuous reading only auto-advances within the same book & chapter.
        if next_verse.book_id != current_end.book_id || next_verse.chapter != current_end.chapter {
            return None;
        }

        let next_tokens = tokenize_spanish(next_verse.text.as_str());
        let content_spoken: Vec<&String> = spoken_tokens
            .iter()
            .filter(|t| t.len() >= 3 && !STOPWORDS.contains(&t.as_str()))
            .collect();

        if content_spoken.len() < 2 {
            return None;
        }

        let matches = content_spoken
            .iter()
            .filter(|tok| next_tokens.iter().any(|nt| nt == **tok))
            .count();

        // Require at least 2 content word matches AND >= 50% overlap with the spoken chunk.
        if matches >= 2 && matches * 2 >= content_spoken.len() {
            Some(next_id)
        } else {
            None
        }
    }
}
