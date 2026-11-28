//! Lỗi biên FFI — chuyển lỗi domain từ `vishare-core` thành message cho Kotlin.

use vishare_core::pairing::{QrError, SessionError};
use vishare_core::transfer::TransferError;

#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum FfiError {
    #[error(transparent)]
    Transport(#[from] vishare_core::transport::error::TransportError),
    #[error(transparent)]
    Sas(#[from] vishare_core::pairing::SasError),
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error(transparent)]
    Transfer(#[from] TransferError),
    #[error(transparent)]
    Qr(#[from] QrError),
    #[error("đối số không hợp lệ: {0}")]
    InvalidArgument(String),
    #[error("khởi tạo runtime thất bại: {0}")]
    Runtime(String),
}
