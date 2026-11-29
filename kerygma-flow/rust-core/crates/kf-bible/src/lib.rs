//! Zero-copy native Rust Bible engine (`.kfb` binary format).
//!
//! - Immutable binary mapped directly via `memmap2` + `rkyv` (no SQLite, no C deps).
//! - Contiguous verse array for O(1) passage slices.
//! - `fst` lexical index mapped zero-copy over the same `Mmap`.
//! - Static CSR graph for pericopes and cross-references.
//! - Deterministic Spanish scripture reference & range parser.

pub mod builder;
pub mod compiler;
pub mod error;
pub mod format;
pub mod normalize;
pub mod parser;
pub mod sample_rvr1960;
pub mod store;

pub use builder::{BibleBuilder, RawBook, RawCrossRef, RawPericope, RawVerse};
pub use error::BibleError;
pub use format::{
    ArchivedBibleArchive, ArchivedBookMeta, ArchivedPericope, ArchivedVerseRecord, BibleArchive,
    BookMeta, Pericope, VerseRecord, KFB_HEADER_SIZE, KFB_MAGIC, KFB_VERSION,
};
pub use normalize::normalize_spanish;
pub use parser::{parse_spanish_reference, ParsedReference};
pub use sample_rvr1960::build_sample_rvr1960_kfb;
pub use store::{BibleStore, VerseSuggestion};
