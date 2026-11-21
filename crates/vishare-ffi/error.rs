/// Lỗi biên FFI — chuyển lỗi domain từ `vishare-core` thành message cho Kotlin.
#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum FfiError {
    #[error(transparent)]
    Transport(#[from] vishare_core::transport::error::TransportError),
    #[error(transparent)]
    Sas(#[from] vishare_core::pairing::SasError),
}
