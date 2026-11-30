//! QR invitation: `vishare-pair.v1?sid=..&nonce=..&addr=..&port=..&fp=..&exp=..`
//! (`docs/pairing-protocol.md` §4.2). Parse thủ công, không thêm dependency.

use std::net::SocketAddr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::sas::{NONCE_LEN, SID_LEN};
use crate::identity;

pub const QR_PREFIX: &str = "vishare-pair.v1";
pub const QR_TTL: Duration = Duration::from_secs(120);

/// Băng tần của nhóm P2P — B join thẳng đúng băng, khỏi quét cả 2.4/5/6 GHz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkBand {
    TwoGhz,
    FiveGhz,
    SixGhz,
}

impl LinkBand {
    /// Giá trị trên QR (`band=2|5|6`).
    pub fn code(self) -> u8 {
        match self {
            Self::TwoGhz => 2,
            Self::FiveGhz => 5,
            Self::SixGhz => 6,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            2 => Some(Self::TwoGhz),
            5 => Some(Self::FiveGhz),
            6 => Some(Self::SixGhz),
            _ => None,
        }
    }

    /// Băng từ tần số trung tâm (MHz) của nhóm do hệ điều hành báo về.
    pub fn from_frequency_mhz(mhz: u32) -> Option<Self> {
        match mhz {
            2400..=2500 => Some(Self::TwoGhz),
            4900..=5925 => Some(Self::FiveGhz),
            5945..=7125 => Some(Self::SixGhz),
            _ => None,
        }
    }
}

/// Thông tin nhóm P2P máy A nhúng vào lời mời để B join-by-credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupCredentials {
    pub ssid: String,
    pub passphrase: String,
    pub band: Option<LinkBand>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    pub sid: [u8; SID_LEN],
    pub nonce: [u8; NONCE_LEN],
    pub addr: SocketAddr,
    pub fingerprint: [u8; 32],
    pub expires_at: u64,
    /// Tuỳ chọn: thông tin nhóm Wi-Fi Direct để B join thẳng không cần discovery.
    pub ssid: Option<String>,
    pub passphrase: Option<String>,
    /// Băng tần nhóm P2P (nếu biết) — B giới hạn quét đúng băng.
    pub band: Option<LinkBand>,
}

impl Invitation {
    /// Sinh lời mời mới: sid/nonce 128-bit từ RNG hệ điều hành, hạn `QR_TTL`.
    pub fn new(addr: SocketAddr, fingerprint: [u8; 32]) -> Result<Self, QrError> {
        Ok(Self {
            sid: random_array()?,
            nonce: random_array()?,
            addr,
            fingerprint,
            expires_at: unix_now().saturating_add(QR_TTL.as_secs()),
            ssid: None,
            passphrase: None,
            band: None,
        })
    }

    /// Gắn thông tin nhóm P2P vào lời mời — B join-by-credentials không cần discovery.
    pub fn with_group_credentials(
        mut self,
        ssid: &str,
        passphrase: &str,
        band: Option<LinkBand>,
    ) -> Self {
        self.ssid = Some(ssid.to_owned());
        self.passphrase = Some(passphrase.to_owned());
        self.band = band;
        self
    }

    pub fn encode(&self) -> String {
        let mut payload = format!(
            "{QR_PREFIX}?sid={}&nonce={}&addr={}&port={}&fp={}&exp={}",
            b64url_encode(&self.sid),
            b64url_encode(&self.nonce),
            self.addr.ip(),
            self.addr.port(),
            identity::hex(&self.fingerprint),
            self.expires_at,
        );
        if let (Some(ssid), Some(pass)) = (&self.ssid, &self.passphrase) {
            payload.push_str(&format!(
                "&ssid={}&pass={}",
                b64url_encode(ssid.as_bytes()),
                b64url_encode(pass.as_bytes()),
            ));
        }
        if let Some(band) = self.band {
            payload.push_str(&format!("&band={}", band.code()));
        }
        payload
    }

    pub fn decode(payload: &str, now: u64) -> Result<Self, QrError> {
        let (prefix, query) = payload.split_once('?').ok_or(QrError::Malformed)?;
        if prefix != QR_PREFIX {
            return Err(QrError::WrongVersion(prefix.to_owned()));
        }

        let mut sid = None;
        let mut nonce = None;
        let mut addr = None;
        let mut port = None;
        let mut fp = None;
        let mut exp = None;
        let mut ssid = None;
        let mut pass = None;
        let mut band = None;
        for field in query.split('&') {
            let (key, value) = field.split_once('=').ok_or(QrError::Malformed)?;
            match key {
                "sid" => sid = Some(value),
                "nonce" => nonce = Some(value),
                "addr" => addr = Some(value),
                "port" => port = Some(value),
                "fp" => fp = Some(value),
                "exp" => exp = Some(value),
                "ssid" => ssid = Some(value),
                "pass" => pass = Some(value),
                "band" => band = Some(value),
                _ => return Err(QrError::UnknownField(key.to_owned())),
            }
        }

        let sid = decode_fixed(sid.ok_or(QrError::MissingField("sid"))?)?;
        let nonce = decode_fixed(nonce.ok_or(QrError::MissingField("nonce"))?)?;
        let addr: std::net::IpAddr = addr
            .ok_or(QrError::MissingField("addr"))?
            .parse()
            .map_err(|_| QrError::Malformed)?;
        let port: u16 = port
            .ok_or(QrError::MissingField("port"))?
            .parse()
            .map_err(|_| QrError::Malformed)?;
        let fingerprint = identity::fingerprint_from_hex(fp.ok_or(QrError::MissingField("fp"))?)
            .map_err(|_| QrError::Malformed)?;
        let expires_at: u64 = exp
            .ok_or(QrError::MissingField("exp"))?
            .parse()
            .map_err(|_| QrError::Malformed)?;

        if now >= expires_at {
            return Err(QrError::Expired);
        }

        let decoded_string = |raw: Option<&str>| -> Result<Option<String>, QrError> {
            match raw {
                None => Ok(None),
                Some(value) => String::from_utf8(b64url_decode(value)?)
                    .map(Some)
                    .map_err(|_| QrError::Malformed),
            }
        };
        let ssid = decoded_string(ssid)?;
        let passphrase = decoded_string(pass)?;
        let band = match band {
            None => None,
            Some(raw) => {
                let code: u8 = raw.parse().map_err(|_| QrError::Malformed)?;
                Some(LinkBand::from_code(code).ok_or(QrError::Malformed)?)
            }
        };

        Ok(Self {
            sid,
            nonce,
            addr: SocketAddr::new(addr, port),
            fingerprint,
            expires_at,
            ssid,
            passphrase,
            band,
        })
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn random_array<const N: usize>() -> Result<[u8; N], QrError> {
    let rng = ring::rand::SystemRandom::new();
    let mut out = [0u8; N];
    ring::rand::SecureRandom::fill(&rng, &mut out)
        .map_err(|err| QrError::Random(err.to_string()))?;
    Ok(out)
}

fn decode_fixed<const N: usize>(value: &str) -> Result<[u8; N], QrError> {
    let bytes = b64url_decode(value)?;
    bytes.try_into().map_err(|_| QrError::Malformed)
}

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64url không padding (RFC 4648 §5).
pub fn b64url_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_ALPHABET[(triple >> 18) as usize & 63] as char);
        out.push(B64_ALPHABET[(triple >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(B64_ALPHABET[(triple >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(B64_ALPHABET[triple as usize & 63] as char);
        }
    }
    out
}

pub fn b64url_decode(value: &str) -> Result<Vec<u8>, QrError> {
    if value.len() % 4 == 1 {
        return Err(QrError::Malformed);
    }
    let mut out = Vec::with_capacity(value.len() * 3 / 4);
    let mut accumulator = 0u32;
    let mut bits = 0u32;
    for byte in value.bytes() {
        let index = B64_ALPHABET
            .iter()
            .position(|candidate| *candidate == byte)
            .ok_or(QrError::Malformed)? as u32;
        accumulator = (accumulator << 6) | index;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((accumulator >> bits) as u8);
        }
    }
    Ok(out)
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum QrError {
    #[error("QR không đúng định dạng")]
    Malformed,
    #[error("QR sai phiên bản: {0}")]
    WrongVersion(String),
    #[error("QR thiếu trường {0}")]
    MissingField(&'static str),
    #[error("QR có trường lạ {0}")]
    UnknownField(String),
    #[error("QR đã hết hạn")]
    Expired,
    #[error("không lấy được RNG: {0}")]
    Random(String),
}
