use thiserror::Error;

#[derive(Debug, Error)]
pub enum BibleError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid .kfb header: {0}")]
    InvalidHeader(&'static str),
    #[error("Archive validation failed: {0}")]
    ArchiveValidation(String),
    #[error("FST index error: {0}")]
    Fst(#[from] fst::Error),
    #[error("Verse range out of bounds: {start_id}..={end_id}")]
    RangeOutOfBounds { start_id: u32, end_id: u32 },
    #[error("Reference not found in .kfb archive")]
    ReferenceNotFound,
}
