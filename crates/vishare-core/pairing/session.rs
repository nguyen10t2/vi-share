//! Pairing session A (host) / B (client): QR → QUIC → HELLO → SAS → PAIR_CONFIRM
//! (`docs/pairing-protocol.md` §7–9).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
#[cfg(unix)]
use std::os::fd::{FromRawFd, RawFd};
use std::sync::Arc;
use std::time::Duration;

use quinn::{Connection, Endpoint, EndpointConfig, RecvStream, SendStream, TokioRuntime, VarInt};

use super::qr::{GroupCredentials, Invitation, QrError, unix_now};
use super::state::{PairingState, PairingStateError, Role, StateMachine};
use super::{SasError, export_sas};
use crate::identity::{EphemeralIdentity, IdentityError};
use crate::protocol::{self, Msg, ProtocolError};
use crate::transport::config::{self, SERVER_NAME};
use crate::transport::error::TransportError;

/// Mã đóng connection khi người dùng từ chối / hủy.
const CLOSE_REJECTED: u32 = 1;
const CLOSE_REASON: &[u8] = b"vishare: pairing rejected";

type Control = (SendStream, RecvStream);

pub struct HostSession {
    _identity: Option<EphemeralIdentity>,
    invitation: Invitation,
    endpoint: Endpoint,
    device_name: String,
    /// Tên máy kia (từ HELLO của máy khách) — UI hiện "Đã kết nối với X".
    peer_name: Option<String>,
    state: StateMachine,
    connection: Option<Connection>,
    control: Option<Control>,
    sas: Option<String>,
}

impl HostSession {
    /// Bind UDP, sinh identity, dựng endpoint server và tạo lời mời QR.
    pub fn create(bind: SocketAddr, device_name: impl Into<String>) -> Result<Self, SessionError> {
        Self::from_socket(UdpSocket::bind(bind)?, None, device_name, None)
    }

    /// Dựng host từ socket UDP đã bind sẵn (FD bàn giao từ Kotlin, hoặc desktop test).
    ///
    /// `advertise` là địa chỉ IP A đưa vào lời mời — cần thiết khi socket bind
    /// `0.0.0.0` (Android P1) còn IP thật là địa chỉ `p2p0` của máy A.
    pub fn from_socket(
        socket: UdpSocket,
        advertise: Option<IpAddr>,
        device_name: impl Into<String>,
        group_credentials: Option<GroupCredentials>,
    ) -> Result<Self, SessionError> {
        let bound = socket.local_addr()?;
        let advertise_addr = SocketAddr::new(advertise.unwrap_or(bound.ip()), bound.port());
        let identity = EphemeralIdentity::generate(Some(bound.ip()))?;
        let server_config = config::server_config_for(&identity)?;
        let endpoint = Endpoint::new(
            EndpointConfig::default(),
            Some(server_config),
            socket,
            Arc::new(TokioRuntime),
        )?;
        let mut invitation = Invitation::new(advertise_addr, identity.fingerprint())?;
        if let Some(group) = group_credentials {
            invitation =
                invitation.with_group_credentials(&group.ssid, &group.passphrase, group.band);
        }

        let mut state = StateMachine::new(Role::Host);
        state.transition(PairingState::InvitationReady)?;

        Ok(Self {
            _identity: Some(identity),
            invitation,
            endpoint,
            device_name: device_name.into(),
            peer_name: None,
            state,
            connection: None,
            control: None,
            sas: None,
        })
    }

    /// Dựng host từ FD socket UDP do Kotlin bàn giao (Kotlin đã `detachFd`).
    ///
    /// # Safety contract
    /// Quyền sở hữu FD chuyển sang Rust; FD được đóng đúng 1 lần khi endpoint drop.
    #[cfg(unix)]
    pub fn from_fd(
        fd: RawFd,
        advertise: Option<IpAddr>,
        device_name: impl Into<String>,
        group_credentials: Option<GroupCredentials>,
    ) -> Result<Self, SessionError> {
        // SAFETY: nhận quyền sở hữu FD trước mọi nhánh lỗi để không leak.
        let socket = unsafe { UdpSocket::from_raw_fd(fd) };
        Self::from_socket(socket, advertise, device_name, group_credentials)
    }

    /// Clone endpoint (giữ handle để hủy kết nối từ thread khác khi FFI gọi `close`).
    pub fn endpoint(&self) -> Endpoint {
        self.endpoint.clone()
    }

    pub fn invitation(&self) -> &Invitation {
        &self.invitation
    }

    pub fn invitation_payload(&self) -> String {
        self.invitation.encode()
    }

    pub fn state(&self) -> PairingState {
        self.state.state()
    }

    pub fn sas(&self) -> Option<&str> {
        self.sas.as_deref()
    }

    /// Tên máy kia lấy từ HELLO (máy chủ nhận từ máy khách).
    pub fn peer_name(&self) -> Option<&str> {
        self.peer_name.as_deref()
    }

    /// Chấp nhận 1 kết nối + HELLO hợp lệ. HELLO sai → đóng connection, **giữ** session.
    pub async fn accept(&mut self, timeout: Duration) -> Result<(), SessionError> {
        if unix_now() >= self.invitation.expires_at {
            return Err(SessionError::QrExpired);
        }

        let (connection, (mut send, mut recv)) = tokio::time::timeout(timeout, async {
            let incoming = self
                .endpoint
                .accept()
                .await
                .ok_or_else(|| SessionError::Closed("endpoint đã đóng".into()))?;
            let connection = incoming.await?;
            let control = connection.accept_bi().await?;
            Ok::<_, SessionError>((connection, control))
        })
        .await
        .map_err(|_| SessionError::Timeout(timeout))??;

        self.state.transition(PairingState::Handshaking)?;

        let hello = tokio::time::timeout(timeout, protocol::read_message(&mut recv))
            .await
            .map_err(|_| SessionError::Timeout(timeout))??;

        let Msg::Hello {
            sid,
            nonce,
            device_name,
        } = hello
        else {
            connection.close(VarInt::from_u32(CLOSE_REJECTED), CLOSE_REASON);
            self.state.transition(PairingState::InvitationReady)?;
            return Err(SessionError::InvalidHello);
        };

        if sid != self.invitation.sid || nonce != self.invitation.nonce {
            connection.close(VarInt::from_u32(CLOSE_REJECTED), CLOSE_REASON);
            self.state.transition(PairingState::InvitationReady)?;
            return Err(SessionError::InvalidHello);
        }

        self.peer_name = Some(device_name);

        let sas = export_sas(&connection, &sid, &nonce)?;
        protocol::write_message(
            &mut send,
            &Msg::HelloAck {
                device_name: self.device_name.clone(),
            },
        )
        .await?;

        self.sas = Some(sas);
        self.connection = Some(connection);
        self.control = Some((send, recv));
        self.state.transition(PairingState::SasPending)?;
        Ok(())
    }

    /// Host chờ PAIR_CONFIRM của B rồi gửi PAIR_CONFIRM của mình → Paired.
    pub async fn confirm(&mut self, timeout: Duration) -> Result<(), SessionError> {
        let (mut send, mut recv) = self.control.take().ok_or(SessionError::NotReady)?;
        let result = tokio::time::timeout(timeout, async {
            match protocol::read_message(&mut recv).await? {
                Msg::PairConfirm => {}
                _ => return Err(SessionError::UnexpectedMessage),
            }
            protocol::write_message(&mut send, &Msg::PairConfirm).await?;
            Ok::<_, SessionError>(())
        })
        .await
        .map_err(|_| SessionError::Timeout(timeout))?;
        self.control = Some((send, recv));
        result?;
        self.state.transition(PairingState::Paired)?;
        Ok(())
    }

    /// Người dùng bấm "Không khớp": hủy session, drop identity, đóng connection.
    pub fn reject(&mut self) {
        self.close_connection();
        self.endpoint
            .close(VarInt::from_u32(CLOSE_REJECTED), CLOSE_REASON);
        let _ = self.state.transition(PairingState::Cancelled);
        self._identity = None;
    }

    pub fn close(&mut self) {
        self.close_connection();
        self.endpoint
            .close(VarInt::from_u32(CLOSE_REJECTED), CLOSE_REASON);
        let _ = self.state.transition(PairingState::Closed);
    }

    fn close_connection(&mut self) {
        if let Some(connection) = self.connection.take() {
            connection.close(VarInt::from_u32(CLOSE_REJECTED), CLOSE_REASON);
        }
        self.control = None;
        self.sas = None;
    }

    /// Sau khi Paired: trả connection + 2 chiều control stream để chạy transfer.
    ///
    /// Endpoint được trả kèm để FFI giữ handle (không đóng khi `self` drop).
    pub fn into_transfer(
        mut self,
    ) -> Result<(Endpoint, Connection, SendStream, RecvStream), SessionError> {
        if self.state.state() != PairingState::Paired {
            return Err(SessionError::NotReady);
        }
        let connection = self.connection.take().ok_or(SessionError::NotReady)?;
        let (send, recv) = self.control.take().ok_or(SessionError::NotReady)?;
        let endpoint = self.endpoint.clone();
        let _ = self.state.transition(PairingState::Transferring);
        Ok((endpoint, connection, send, recv))
    }
}

pub struct ClientSession {
    endpoint: Endpoint,
    invitation: Invitation,
    connection: Connection,
    control: Control,
    state: StateMachine,
    sas: Option<String>,
    /// Tên máy kia (từ HELLO_ACK của máy chủ) — UI hiện "Đã kết nối với X".
    peer_name: Option<String>,
}

impl ClientSession {
    /// Kiểm hạn QR, kết nối, ghim fingerprint, gửi HELLO, nhận HELLO_ACK, tính SAS.
    pub async fn connect(
        invitation: Invitation,
        device_name: impl Into<String>,
        timeout: Duration,
    ) -> Result<Self, SessionError> {
        if unix_now() >= invitation.expires_at {
            return Err(SessionError::QrExpired);
        }

        let bind = match invitation.addr.ip() {
            IpAddr::V4(_) => SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
            IpAddr::V6(_) => SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0),
        };
        let socket = UdpSocket::bind(bind)?;
        let mut endpoint = Endpoint::new(
            EndpointConfig::default(),
            None,
            socket,
            Arc::new(TokioRuntime),
        )?;
        endpoint.set_default_client_config(config::client_config_pinned(invitation.fingerprint)?);

        let mut state = StateMachine::new(Role::Client);
        state.transition(PairingState::QrScanned)?;
        state.transition(PairingState::Connecting)?;

        let device_name = device_name.into();
        let (connection, (send, recv), sas, peer_name) = tokio::time::timeout(timeout, async {
            let connection = endpoint.connect(invitation.addr, SERVER_NAME)?.await?;
            let (mut send, mut recv) = connection.open_bi().await?;
            protocol::write_message(
                &mut send,
                &Msg::Hello {
                    sid: invitation.sid,
                    nonce: invitation.nonce,
                    device_name: device_name.clone(),
                },
            )
            .await?;
            let peer_name = match protocol::read_message(&mut recv).await? {
                Msg::HelloAck { device_name } => device_name,
                _ => return Err(SessionError::UnexpectedMessage),
            };
            let sas = export_sas(&connection, &invitation.sid, &invitation.nonce)?;
            Ok::<_, SessionError>((connection, (send, recv), sas, peer_name))
        })
        .await
        .map_err(|_| SessionError::Timeout(timeout))??;

        state.transition(PairingState::Verifying)?;
        state.transition(PairingState::SasPending)?;

        Ok(Self {
            endpoint,
            invitation,
            connection,
            control: (send, recv),
            state,
            sas: Some(sas),
            peer_name: Some(peer_name),
        })
    }

    /// Kênh QR: decode payload (do Kotlin quét/copy) rồi kết nối.
    pub async fn connect_payload(
        payload: &str,
        device_name: impl Into<String>,
        timeout: Duration,
    ) -> Result<Self, SessionError> {
        let invitation = Invitation::decode(payload, unix_now())?;
        Self::connect(invitation, device_name, timeout).await
    }

    pub fn endpoint(&self) -> Endpoint {
        self.endpoint.clone()
    }

    /// Sau khi Paired: trả connection + 2 chiều control stream để chạy transfer.
    pub fn into_transfer(
        mut self,
    ) -> Result<(Endpoint, Connection, SendStream, RecvStream), SessionError> {
        if self.state.state() != PairingState::Paired {
            return Err(SessionError::NotReady);
        }
        let (send, recv) = self.control;
        let endpoint = self.endpoint.clone();
        let _ = self.state.transition(PairingState::Transferring);
        Ok((endpoint, self.connection, send, recv))
    }

    pub fn state(&self) -> PairingState {
        self.state.state()
    }

    pub fn sas(&self) -> Option<&str> {
        self.sas.as_deref()
    }

    /// Tên máy kia lấy từ HELLO_ACK (máy khách nhận từ máy chủ).
    pub fn peer_name(&self) -> Option<&str> {
        self.peer_name.as_deref()
    }

    pub fn invitation(&self) -> &Invitation {
        &self.invitation
    }

    /// Client gửi PAIR_CONFIRM rồi chờ PAIR_CONFIRM của A → Paired.
    pub async fn confirm(&mut self, timeout: Duration) -> Result<(), SessionError> {
        let (send, recv) = &mut self.control;
        let result = tokio::time::timeout(timeout, async {
            protocol::write_message(send, &Msg::PairConfirm).await?;
            match protocol::read_message(recv).await? {
                Msg::PairConfirm => Ok::<_, SessionError>(()),
                _ => Err(SessionError::UnexpectedMessage),
            }
        })
        .await
        .map_err(|_| SessionError::Timeout(timeout))?;
        result?;
        self.state.transition(PairingState::Paired)?;
        Ok(())
    }

    pub fn reject(&mut self) {
        self.connection
            .close(VarInt::from_u32(CLOSE_REJECTED), CLOSE_REASON);
        self.endpoint
            .close(VarInt::from_u32(CLOSE_REJECTED), CLOSE_REASON);
        let _ = self.state.transition(PairingState::Cancelled);
        self.sas = None;
    }

    pub fn close(&mut self) {
        self.connection
            .close(VarInt::from_u32(CLOSE_REJECTED), CLOSE_REASON);
        self.endpoint
            .close(VarInt::from_u32(CLOSE_REJECTED), CLOSE_REASON);
        let _ = self.state.transition(PairingState::Closed);
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("transport: {0}")]
    Transport(#[from] TransportError),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("connect: {0}")]
    Connect(#[from] quinn::ConnectError),
    #[error("connection: {0}")]
    Connection(#[from] quinn::ConnectionError),
    #[error("identity: {0}")]
    Identity(#[from] IdentityError),
    #[error("protocol: {0}")]
    Protocol(#[from] ProtocolError),
    #[error("sas: {0}")]
    Sas(#[from] SasError),
    #[error("state: {0}")]
    State(#[from] PairingStateError),
    #[error("QR: {0}")]
    Qr(#[from] QrError),
    #[error("QR đã hết hạn")]
    QrExpired,
    #[error("HELLO sai sid/nonce hoặc sai loại message")]
    InvalidHello,
    #[error("message không đúng thứ tự")]
    UnexpectedMessage,
    #[error("session chưa sẵn sàng")]
    NotReady,
    #[error("timeout sau {0:?}")]
    Timeout(Duration),
    #[error("session đã đóng: {0}")]
    Closed(String),
}
