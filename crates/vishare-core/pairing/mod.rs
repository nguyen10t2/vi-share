//! Pairing: sinh SAS từ TLS exporter của QUIC connection (`docs/pairing-protocol.md` §5).

mod error;
pub mod sas;

#[cfg(test)]
mod tests;

pub use error::SasError;
pub use sas::{NONCE_LEN, SAS_LABEL, SAS_OUTPUT_LEN, SID_LEN};

use quinn::Connection;

/// Tính SAS từ connection hiện hành: cả 2 phía gọi với cùng `sid`/`nonce` sẽ ra cùng số.
pub fn export_sas(
    connection: &Connection,
    sid: &[u8],
    nonce: &[u8],
) -> Result<String, SasError> {
    let context = sas::sas_context(sid, nonce)?;
    let mut output = [0u8; sas::SAS_OUTPUT_LEN];
    connection
        .export_keying_material(&mut output, sas::SAS_LABEL, &context)
        .map_err(|err| SasError::ExportFailed(format!("{err:?}")))?;
    Ok(sas::derive_sas(output))
}
