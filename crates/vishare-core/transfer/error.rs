/// Lỗi transfer (`docs/architecture.md` §4).
#[derive(Debug, thiserror::Error)]
pub enum TransferError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("protocol: {0}")]
    Protocol(#[from] crate::protocol::ProtocolError),
    #[error("quinn: {0}")]
    Quinn(String),
    #[error("peer từ chối: {0:?}")]
    Rejected(crate::protocol::RejectReason),
    #[error("transfer bị hủy")]
    Cancelled,
    #[error("timeout sau {0:?}")]
    Timeout(std::time::Duration),
    #[error("tên file không an toàn: {0}")]
    InvalidFilename(String),
    #[error("kích thước sai: khai báo {expected}, nhận {actual}")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("BLAKE3 không khớp")]
    DigestMismatch,
    #[error("message không đúng thứ tự: {0}")]
    UnexpectedMessage(String),
    #[error("control stream đã đóng")]
    Closed,
    #[error("đang gửi một file khác")]
    Busy,
    #[error("mã transfer đã tồn tại")]
    Duplicate,
    #[error("tin nhắn rỗng hoặc quá dài")]
    InvalidChat,
}
