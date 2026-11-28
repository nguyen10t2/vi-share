/// Lỗi sinh/đọc identity ephemeral (`docs/pairing-protocol.md` §2).
#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("sinh key/cert thất bại: {0}")]
    Generate(String),
    #[error("fingerprint hex phải dài 64 ký tự, nhận {0}")]
    InvalidFingerprintLength(usize),
    #[error("fingerprint hex không hợp lệ: {0}")]
    InvalidFingerprintHex(String),
}
