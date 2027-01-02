//! Control-plane protocol: `enum Msg` + framing `[u32 LE length][postcard]`
//! (`docs/architecture.md` §4).

mod error;

pub use error::ProtocolError;

use quinn::{RecvStream, SendStream};
use serde::{Deserialize, Serialize};

/// ALPN của toàn bộ app.
pub use crate::transport::config::ALPN;

/// Kích thước payload tối đa của một message control.
pub const MAX_MESSAGE_SIZE: usize = 64 * 1024;

/// Header độ dài frame (u32 LE).
const LENGTH_PREFIX: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Msg {
    // --- Pairing ---
    Hello {
        sid: [u8; 16],
        nonce: [u8; 16],
        device_name: String,
    },
    HelloAck {
        device_name: String,
    },
    PairConfirm,

    // --- Transfer ---
    // `blake3` chỉ có ở `FileComplete` (sau khi truyền xong): bên gửi hash trong lúc
    // gửi, không hash trước — nhờ đó file chỉ đọc 1 lần, hết thời gian chờ trước truyền.
    TransferRequest {
        file_id: u64,
        filename: String,
        size: u64,
    },
    TransferAccept {
        file_id: u64,
    },
    TransferReject {
        file_id: u64,
        reason: RejectReason,
    },
    TransferCancel {
        file_id: u64,
    },
    FileMetadata {
        file_id: u64,
        filename: String,
        size: u64,
    },
    FileComplete {
        file_id: u64,
        blake3: [u8; 32],
    },
    ResumeRequest {
        file_id: u64,
        offset: u64,
    },
    ResumeAck {
        file_id: u64,
        offset: u64,
    },
    /// Người nhận xác nhận đã verify BLAKE3 — người gửi chỉ báo Done sau message này.
    TransferDone {
        file_id: u64,
    },
    /// The receiver is still waiting to start or decide this request.
    TransferQueued {
        file_id: u64,
    },
    ChatMessage {
        text: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RejectReason {
    Declined,
    Busy,
    InsufficientSpace,
    Unsupported,
}

impl Msg {
    /// `file_id` nếu message thuộc về một transfer (dùng để route theo file).
    pub fn file_id(&self) -> Option<u64> {
        match self {
            Msg::TransferRequest { file_id, .. }
            | Msg::TransferAccept { file_id }
            | Msg::TransferReject { file_id, .. }
            | Msg::TransferCancel { file_id }
            | Msg::FileMetadata { file_id, .. }
            | Msg::FileComplete { file_id, .. }
            | Msg::ResumeRequest { file_id, .. }
            | Msg::ResumeAck { file_id, .. }
            | Msg::TransferDone { file_id }
            | Msg::TransferQueued { file_id } => Some(*file_id),
            Msg::Hello { .. }
            | Msg::HelloAck { .. }
            | Msg::PairConfirm
            | Msg::ChatMessage { .. } => None,
        }
    }
}

/// Encode thành frame hoàn chỉnh (đã có length prefix).
pub fn encode(msg: &Msg) -> Result<Vec<u8>, ProtocolError> {
    let payload =
        postcard::to_allocvec(msg).map_err(|err| ProtocolError::Encode(err.to_string()))?;
    if payload.len() > MAX_MESSAGE_SIZE {
        return Err(ProtocolError::TooLarge {
            actual: payload.len(),
            max: MAX_MESSAGE_SIZE,
        });
    }
    let mut frame = Vec::with_capacity(LENGTH_PREFIX + payload.len());
    frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    frame.extend_from_slice(&payload);
    Ok(frame)
}

/// Decode payload (không gồm length prefix).
pub fn decode(payload: &[u8]) -> Result<Msg, ProtocolError> {
    if payload.len() > MAX_MESSAGE_SIZE {
        return Err(ProtocolError::TooLarge {
            actual: payload.len(),
            max: MAX_MESSAGE_SIZE,
        });
    }
    postcard::from_bytes(payload).map_err(|err| ProtocolError::Decode(err.to_string()))
}

pub async fn write_message(send: &mut SendStream, msg: &Msg) -> Result<(), ProtocolError> {
    let frame = encode(msg)?;
    send.write_all(&frame)
        .await
        .map_err(|err| ProtocolError::Io(err.to_string()))
}

pub async fn read_message(recv: &mut RecvStream) -> Result<Msg, ProtocolError> {
    let mut length = [0u8; LENGTH_PREFIX];
    recv.read_exact(&mut length)
        .await
        .map_err(|err| ProtocolError::Io(err.to_string()))?;
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_MESSAGE_SIZE {
        return Err(ProtocolError::TooLarge {
            actual: length,
            max: MAX_MESSAGE_SIZE,
        });
    }
    let mut payload = vec![0u8; length];
    recv.read_exact(&mut payload)
        .await
        .map_err(|err| ProtocolError::Io(err.to_string()))?;
    decode(&payload)
}

/// Kiểm tra tên file nhận: basename UTF-8, không path, không control chars.
pub fn is_safe_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\'])
        && !name.chars().any(|ch| ch.is_control())
}

#[cfg(test)]
mod tests;
