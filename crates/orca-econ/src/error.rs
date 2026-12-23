use thiserror::Error;

#[derive(Debug, Error)]
pub enum EconError {
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("serialization failed: {0}")]
    Serialization(String),
    #[error("compression failed: {0}")]
    Compression(String),
    #[error("payload size {size} bytes exceeds limit {limit} bytes")]
    PayloadTooLarge { size: usize, limit: usize },
    #[error("decompressed payload exceeds limit {limit} bytes")]
    DecompressedTooLarge { limit: usize },
    #[error("protocol version mismatch: got {got}, expected {expected}")]
    ProtocolMismatch { got: u16, expected: u16 },
    #[error("parse error: {0}")]
    ParseError(String),
    #[error("checksum mismatch: expected {expected}, got {actual}")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("unsupported format: {0}")]
    UnsupportedFormat(String),
    #[error("I/O error: {0}")]
    Io(String),
}
