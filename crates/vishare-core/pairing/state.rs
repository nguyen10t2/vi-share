//! State machine pairing A/B (`docs/pairing-protocol.md` §8) + timeout constants.

use std::time::Duration;

/// Timeout QR hết hạn (§7).
pub const QR_TIMEOUT: Duration = Duration::from_secs(120);
/// Timeout handshake QUIC.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
/// Timeout chờ người dùng xác nhận SAS (§5.4).
pub const SAS_TIMEOUT: Duration = Duration::from_secs(120);
/// Timeout chờ PAIR_CONFIRM của peer.
pub const PAIR_CONFIRM_TIMEOUT: Duration = Duration::from_secs(30);
/// Timeout kết nối client tới A.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Số lần SAS lệch liên tiếp tối đa trước khi hủy session (§5.2).
pub const MAX_SAS_MISMATCHES: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Host,
    Client,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingState {
    Idle,
    /// A: đã tạo session, hiển thị QR.
    InvitationReady,
    /// B: đã quét QR hợp lệ.
    QrScanned,
    Connecting,
    Verifying,
    Handshaking,
    SasPending,
    Paired,
    Transferring,
    Cancelled,
    Closed,
}

#[derive(Debug, thiserror::Error)]
pub enum PairingStateError {
    #[error("transition không hợp lệ: {from:?} → {to:?}")]
    InvalidTransition {
        from: PairingState,
        to: PairingState,
    },
}

pub struct StateMachine {
    role: Role,
    state: PairingState,
    sas_mismatches: u8,
}

impl StateMachine {
    pub fn new(role: Role) -> Self {
        Self {
            role,
            state: PairingState::Idle,
            sas_mismatches: 0,
        }
    }

    pub fn state(&self) -> PairingState {
        self.state
    }

    pub fn transition(&mut self, next: PairingState) -> Result<(), PairingStateError> {
        if self.allowed(next) {
            self.state = next;
            Ok(())
        } else {
            Err(PairingStateError::InvalidTransition {
                from: self.state,
                to: next,
            })
        }
    }

    /// Ghi nhận một lần người dùng bấm "Không khớp". Trả `true` khi session bị hủy.
    pub fn record_sas_mismatch(&mut self) -> Result<bool, PairingStateError> {
        if self.state != PairingState::SasPending {
            return Err(PairingStateError::InvalidTransition {
                from: self.state,
                to: PairingState::SasPending,
            });
        }
        self.sas_mismatches += 1;
        if self.sas_mismatches >= MAX_SAS_MISMATCHES {
            self.state = PairingState::Cancelled;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn allowed(&self, next: PairingState) -> bool {
        use PairingState::*;
        match (self.role, self.state) {
            (Role::Host, Idle) => next == InvitationReady,
            (Role::Host, InvitationReady) => matches!(next, Handshaking | Closed),
            (Role::Host, Handshaking) => matches!(next, InvitationReady | SasPending | Closed),
            (Role::Host, SasPending) => {
                matches!(next, Paired | Cancelled | InvitationReady | Closed)
            }
            (Role::Host, Paired) => matches!(next, Transferring | Closed),
            (Role::Host, Transferring) => matches!(next, Paired | Closed),
            (Role::Host, Cancelled) => next == Closed,

            (Role::Client, Idle) => next == QrScanned,
            (Role::Client, QrScanned) => next == Connecting,
            (Role::Client, Connecting) => matches!(next, Verifying | Closed),
            (Role::Client, Verifying) => matches!(next, SasPending | QrScanned | Closed),
            (Role::Client, SasPending) => matches!(next, Paired | Cancelled | Closed),
            (Role::Client, Paired) => matches!(next, Transferring | Closed),
            (Role::Client, Transferring) => matches!(next, Paired | Closed),
            (Role::Client, Cancelled) => next == Closed,

            (_, Closed) => false,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;
