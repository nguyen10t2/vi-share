//! Sinh SAS từ TLS exporter — 2 peer tự ra cùng số (`docs/pairing-protocol.md` §5.1).

/// Label exporter (RFC 5705) — **phải giống hệt nhau** trên cả 2 máy.
pub const SAS_LABEL: &[u8] = b"vishare sas v1";

/// Số byte lấy từ exporter trước khi rút gọn.
pub const SAS_OUTPUT_LEN: usize = 4;

/// Độ dài `sid` trong lời mời pairing (128-bit, `docs/pairing-protocol.md` §4).
pub const SID_LEN: usize = 16;

/// Độ dài `nonce` trong lời mời pairing (128-bit).
pub const NONCE_LEN: usize = 16;

/// Modulo rút gọn: 8 chữ số ≈ 26 bit (§5.1).
const SAS_MODULUS: u32 = 100_000_000;

/// Tổng số chữ số hiển thị.
const SAS_DIGIT_COUNT: usize = 8;

/// Nhóm chữ số khi hiển thị: `"1234 5678"`.
const SAS_GROUP_LEN: usize = 4;

/// Context exporter = `sid(16B) || nonce(16B)` — gắn SAS với đúng lời mời pairing.
pub fn sas_context(sid: &[u8], nonce: &[u8]) -> Result<Vec<u8>, super::SasError> {
    if sid.len() != SID_LEN {
        return Err(super::SasError::InvalidSidLength {
            expected: SID_LEN,
            actual: sid.len(),
        });
    }
    if nonce.len() != NONCE_LEN {
        return Err(super::SasError::InvalidNonceLength {
            expected: NONCE_LEN,
            actual: nonce.len(),
        });
    }
    let mut context = Vec::with_capacity(SID_LEN + NONCE_LEN);
    context.extend_from_slice(sid);
    context.extend_from_slice(nonce);
    Ok(context)
}

/// Rút gọn output exporter thành SAS hiển thị `"1234 5678"`.
pub fn derive_sas(exporter_output: [u8; SAS_OUTPUT_LEN]) -> String {
    let number = u32::from_be_bytes(exporter_output) % SAS_MODULUS;
    let digits = format!("{:0width$}", number, width = SAS_DIGIT_COUNT);
    format!("{} {}", &digits[..SAS_GROUP_LEN], &digits[SAS_GROUP_LEN..])
}
