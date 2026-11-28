/// Lỗi framing/parse control stream (`docs/architecture.md` §4.1).
#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("message vượt {max} byte: {actual}")]
    TooLarge { actual: usize, max: usize },
    #[error("postcard encode: {0}")]
    Encode(String),
    #[error("postcard decode: {0}")]
    Decode(String),
    #[error("io control stream: {0}")]
    Io(String),
}
