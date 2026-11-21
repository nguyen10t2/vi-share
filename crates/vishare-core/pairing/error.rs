/// Lỗi khi sinh SAS từ TLS exporter (`docs/pairing-protocol.md` §5).
#[derive(Debug, thiserror::Error)]
pub enum SasError {
    #[error("sid phải dài {expected} byte, nhận {actual}")]
    InvalidSidLength { expected: usize, actual: usize },
    #[error("nonce phải dài {expected} byte, nhận {actual}")]
    InvalidNonceLength { expected: usize, actual: usize },
    #[error("export_keying_material thất bại: {0}")]
    ExportFailed(String),
    #[error("transport: {0}")]
    Transport(#[from] crate::transport::error::TransportError),
}
