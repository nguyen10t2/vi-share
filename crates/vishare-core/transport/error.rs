use std::net::AddrParseError;
use std::time::Duration;

/// Lỗi của data-plane transport (xây dựng endpoint, handshake, accept).
#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("địa chỉ local '{addr}' không hợp lệ: {source}")]
    InvalidLocalAddr {
        addr: String,
        source: AddrParseError,
    },
    #[error("địa chỉ remote '{addr}' không hợp lệ: {source}")]
    InvalidRemoteAddr {
        addr: String,
        source: AddrParseError,
    },
    #[error("endpoint đã được khởi động trước đó")]
    AlreadyStarted,
    #[error("endpoint chưa được khởi động")]
    NotStarted,
    #[error("chưa có QUIC connection (handshake chưa xong)")]
    NoConnection,
    #[error("endpoint đã đóng, không còn nhận kết nối")]
    EndpointClosed,
    #[error("khởi tạo tokio runtime thất bại: {0}")]
    RuntimeInit(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("không bắt đầu kết nối được: {0}")]
    Connect(#[from] quinn::ConnectError),
    #[error("lỗi QUIC connection: {0}")]
    Connection(#[from] quinn::ConnectionError),
    #[error("handshake timeout sau {0:?}")]
    HandshakeTimeout(Duration),
    #[error("accept timeout sau {0:?}")]
    AcceptTimeout(Duration),
    #[error("cấu hình TLS thất bại: {0}")]
    Tls(String),
    #[error("sinh certificate thất bại: {0}")]
    Certificate(String),
}
