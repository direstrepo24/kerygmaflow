use rkyv::{Archive, Deserialize, Serialize};

pub const KFB_MAGIC: [u8; 4] = *b"KFB1";
pub const KFB_VERSION: u16 = 1;
/// 32-byte header guarantees 16-byte alignment for the embedded `rkyv` payload.
pub const KFB_HEADER_SIZE: usize = 32;

/// Book metadata inside the immutable `.kfb` archive.
#[derive(Debug, Clone, Archive, Serialize, Deserialize)]
#[rkyv(compare(PartialEq), derive(Debug))]
pub struct BookMeta {
    pub id: u8,
    pub name: String,
    pub canonical_key: String,
    pub start_verse_id: u32,
    pub verse_count: u32,
}

/// Contiguous verse record enabling O(1) zero-copy passage slicing.
#[derive(Debug, Clone, Archive, Serialize, Deserialize)]
#[rkyv(compare(PartialEq), derive(Debug))]
pub struct VerseRecord {
    pub id: u32,
    pub book_id: u8,
    pub chapter: u16,
    pub verse: u16,
    pub pericope_id: u32,
    pub text: String,
}

/// Pericope (thematic section) spanning a contiguous verse slice `[start_verse_id..=end_verse_id]`.
#[derive(Debug, Clone, Archive, Serialize, Deserialize)]
#[rkyv(compare(PartialEq), derive(Debug))]
pub struct Pericope {
    pub id: u32,
    pub title: String,
    pub start_verse_id: u32,
    pub end_verse_id: u32,
}

/// Root `rkyv` archive stored in `.kfb`.
///
/// Contains:
/// - Contiguous `verses` array (O(1) passage slices)
/// - `pericopes` table
/// - Static CSR cross-reference graph (`cross_ref_offsets` + `cross_ref_targets`)
/// - Inverted posting lists (`posting_offsets` + `posting_verses`) indexed by the companion `fst::Map`
#[derive(Debug, Clone, Archive, Serialize, Deserialize)]
#[rkyv(derive(Debug))]
pub struct BibleArchive {
    pub translation: String,
    pub books: Vec<BookMeta>,
    pub verses: Vec<VerseRecord>,
    pub pericopes: Vec<Pericope>,
    /// CSR offsets for cross-references (length = `verses.len() + 1`).
    pub cross_ref_offsets: Vec<u32>,
    /// CSR target verse IDs for cross-references.
    pub cross_ref_targets: Vec<u32>,
    /// CSR offsets for lexical postings referenced by `fst::Map` values.
    pub posting_offsets: Vec<u32>,
    /// Verse IDs for each lexical term posting list.
    pub posting_verses: Vec<u32>,
}

/// Binary layout of the 32-byte `.kfb` header:
/// - `[0..4]`   magic (`b"KFB1"`)
/// - `[4..6]`   version (`u16` LE)
/// - `[6..8]`   reserved (`u16` LE)
/// - `[8..16]`  rkyv payload length (`u64` LE)
/// - `[16..24]` fst payload offset (`u64` LE)
/// - `[24..32]` fst payload length (`u64` LE)
#[derive(Debug, Clone, Copy)]
pub struct KfbHeader {
    pub version: u16,
    pub rkyv_len: u64,
    pub fst_offset: u64,
    pub fst_len: u64,
}

impl KfbHeader {
    pub fn to_bytes(self) -> [u8; KFB_HEADER_SIZE] {
        let mut buf = [0u8; KFB_HEADER_SIZE];
        buf[0..4].copy_from_slice(&KFB_MAGIC);
        buf[4..6].copy_from_slice(&self.version.to_le_bytes());
        buf[8..16].copy_from_slice(&self.rkyv_len.to_le_bytes());
        buf[16..24].copy_from_slice(&self.fst_offset.to_le_bytes());
        buf[24..32].copy_from_slice(&self.fst_len.to_le_bytes());
        buf
    }

    pub fn from_bytes(buf: &[u8]) -> Option<Self> {
        if buf.len() < KFB_HEADER_SIZE || buf[0..4] != KFB_MAGIC {
            return None;
        }
        let version = u16::from_le_bytes([buf[4], buf[5]]);
        let rkyv_len = u64::from_le_bytes(buf[8..16].try_into().ok()?);
        let fst_offset = u64::from_le_bytes(buf[16..24].try_into().ok()?);
        let fst_len = u64::from_le_bytes(buf[24..32].try_into().ok()?);
        Some(Self {
            version,
            rkyv_len,
            fst_offset,
            fst_len,
        })
    }
}
