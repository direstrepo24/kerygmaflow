use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Write;
use std::path::Path;

use fst::MapBuilder;

use crate::error::BibleError;
use crate::format::{
    BibleArchive, BookMeta, KfbHeader, Pericope, VerseRecord, KFB_HEADER_SIZE, KFB_VERSION,
};
use crate::normalize::tokenize_spanish;

#[derive(Debug, Clone)]
pub struct RawBook {
    pub id: u8,
    pub name: String,
    pub canonical_key: String,
}

#[derive(Debug, Clone)]
pub struct RawVerse {
    pub book_id: u8,
    pub chapter: u16,
    pub verse: u16,
    pub pericope_id: u32,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct RawPericope {
    pub id: u32,
    pub title: String,
    pub start_book_id: u8,
    pub start_chapter: u16,
    pub start_verse: u16,
    pub end_book_id: u8,
    pub end_chapter: u16,
    pub end_verse: u16,
}

#[derive(Debug, Clone, Copy)]
pub struct RawCrossRef {
    pub from: (u8, u16, u16),
    pub to: (u8, u16, u16),
}

/// Compiles raw books, verses, pericopes, and cross-references into an immutable `.kfb` file.
pub struct BibleBuilder {
    translation: String,
    books: Vec<RawBook>,
    verses: Vec<RawVerse>,
    pericopes: Vec<RawPericope>,
    cross_refs: Vec<RawCrossRef>,
}

impl BibleBuilder {
    pub fn new(translation: impl Into<String>) -> Self {
        Self {
            translation: translation.into(),
            books: Vec::new(),
            verses: Vec::new(),
            pericopes: Vec::new(),
            cross_refs: Vec::new(),
        }
    }

    pub fn add_book(mut self, book: RawBook) -> Self {
        self.books.push(book);
        self
    }

    pub fn add_verse(mut self, verse: RawVerse) -> Self {
        self.verses.push(verse);
        self
    }

    pub fn add_pericope(mut self, pericope: RawPericope) -> Self {
        self.pericopes.push(pericope);
        self
    }

    pub fn add_cross_ref(mut self, cross_ref: RawCrossRef) -> Self {
        self.cross_refs.push(cross_ref);
        self
    }

    pub fn write_to_file(mut self, path: impl AsRef<Path>) -> Result<(), BibleError> {
        // Ensure canonical ordering for binary search and O(1) contiguous slices.
        self.verses
            .sort_by_key(|v| (v.book_id, v.chapter, v.verse));
        self.books.sort_by_key(|b| b.id);

        let mut ref_to_id: BTreeMap<(u8, u16, u16), u32> = BTreeMap::new();
        let mut verses = Vec::with_capacity(self.verses.len());
        for (idx, rv) in self.verses.into_iter().enumerate() {
            let id = idx as u32;
            ref_to_id.insert((rv.book_id, rv.chapter, rv.verse), id);
            verses.push(VerseRecord {
                id,
                book_id: rv.book_id,
                chapter: rv.chapter,
                verse: rv.verse,
                pericope_id: rv.pericope_id,
                text: rv.text,
            });
        }

        // Build book spans.
        let mut books = Vec::with_capacity(self.books.len());
        for rb in self.books {
            let mut start = None;
            let mut count = 0u32;
            for v in &verses {
                if v.book_id == rb.id {
                    if start.is_none() {
                        start = Some(v.id);
                    }
                    count += 1;
                }
            }
            books.push(BookMeta {
                id: rb.id,
                name: rb.name,
                canonical_key: rb.canonical_key,
                start_verse_id: start.unwrap_or(0),
                verse_count: count,
            });
        }

        // Build pericopes.
        let mut pericopes = Vec::with_capacity(self.pericopes.len());
        for rp in self.pericopes {
            if let (Some(&start_id), Some(&end_id)) = (
                ref_to_id.get(&(rp.start_book_id, rp.start_chapter, rp.start_verse)),
                ref_to_id.get(&(rp.end_book_id, rp.end_chapter, rp.end_verse)),
            ) {
                pericopes.push(Pericope {
                    id: rp.id,
                    title: rp.title,
                    start_verse_id: start_id,
                    end_verse_id: end_id,
                });
            }
        }
        pericopes.sort_by_key(|p| p.id);

        // Build static CSR graph for cross-references.
        let mut adj: Vec<BTreeSet<u32>> = vec![BTreeSet::new(); verses.len()];
        for cr in self.cross_refs {
            if let (Some(&from_id), Some(&to_id)) = (ref_to_id.get(&cr.from), ref_to_id.get(&cr.to))
            {
                adj[from_id as usize].insert(to_id);
            }
        }
        let mut cross_ref_offsets = Vec::with_capacity(verses.len() + 1);
        let mut cross_ref_targets = Vec::new();
        cross_ref_offsets.push(0u32);
        for neighbors in adj {
            cross_ref_targets.extend(neighbors);
            cross_ref_offsets.push(cross_ref_targets.len() as u32);
        }

        // Build inverted lexical index + FST map (keys sorted lexicographically by BTreeMap).
        let mut postings: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
        for v in &verses {
            for tok in tokenize_spanish(&v.text) {
                if tok.len() >= 2 {
                    postings.entry(tok).or_default().insert(v.id);
                }
            }
        }

        let mut posting_offsets = Vec::with_capacity(postings.len() + 1);
        let mut posting_verses = Vec::new();
        posting_offsets.push(0u32);

        let mut fst_buf = Vec::new();
        let mut fst_builder = MapBuilder::new(&mut fst_buf)?;
        for (term_idx, (term, verse_ids)) in postings.into_iter().enumerate() {
            fst_builder.insert(term.as_bytes(), term_idx as u64)?;
            posting_verses.extend(verse_ids);
            posting_offsets.push(posting_verses.len() as u32);
        }
        fst_builder.finish()?;

        let archive = BibleArchive {
            translation: self.translation,
            books,
            verses,
            pericopes,
            cross_ref_offsets,
            cross_ref_targets,
            posting_offsets,
            posting_verses,
        };

        let rkyv_bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&archive)
            .map_err(|e| BibleError::ArchiveValidation(e.to_string()))?;

        // Align FST offset to 16 bytes for clean memory layout.
        let rkyv_end = KFB_HEADER_SIZE + rkyv_bytes.len();
        let pad_len = (16 - (rkyv_end % 16)) % 16;
        let fst_offset = (rkyv_end + pad_len) as u64;

        let header = KfbHeader {
            version: KFB_VERSION,
            rkyv_len: rkyv_bytes.len() as u64,
            fst_offset,
            fst_len: fst_buf.len() as u64,
        };

        let mut file = File::create(path)?;
        file.write_all(&header.to_bytes())?;
        file.write_all(&rkyv_bytes)?;
        if pad_len > 0 {
            let zeros = [0u8; 16];
            file.write_all(&zeros[..pad_len])?;
        }
        file.write_all(&fst_buf)?;
        file.flush()?;
        Ok(())
    }
}
