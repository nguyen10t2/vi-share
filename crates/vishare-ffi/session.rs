//! Object `Session` cho Kotlin: QR → QUIC → SAS → Paired → transfer theo FD.
//!
//! Mọi hàm đều **blocking** — Kotlin gọi từ executor (giống API PoC `api.rs`).
//! Mỗi `Session` có một tokio runtime riêng để drive quinn; các thao tác dài
//! (accept/connect/transfer) giữ lock của chính nó, không chặn `close()`.
//!
//! shortcut: blocking + poll (`next_request`/`wait_result`) thay vì `async fn` +
//! foreign trait `SessionListener` — đủ cho MVP; thêm listener khi cần progress real-time.

use std::net::IpAddr;
use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard, PoisonError};
use std::time::Duration;

use quinn::{Connection, Endpoint, RecvStream, SendStream, VarInt};
use tokio::runtime::Runtime;
use tokio::sync::Mutex as AsyncMutex;
use vishare_core::transport::state::runtime as global_runtime;

use vishare_core::identity::hex;
use vishare_core::pairing::qr::{self, GroupCredentials, Invitation, LinkBand, QrError};
use vishare_core::pairing::{ClientSession, HostSession, PairingState};
use vishare_core::protocol::RejectReason;
use vishare_core::transfer::{self, Completed, Decision, IncomingFile, Receiver, Sender, Target};

use crate::error::FfiError;

/// Mã đóng connection khi chủ động dừng session.
const CLOSE_CODE: u32 = 1;
const CLOSE_REASON: &[u8] = b"vishare: session closed";

#[derive(Debug, Clone, uniffi::Record)]
pub struct IncomingInfo {
    pub file_id: u64,
    pub filename: String,
    pub size: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ProgressInfo {
    pub filename: String,
    pub sent: u64,
    pub total: u64,
    /// true = đang gửi đi, false = đang nhận — UI cần phân biệt khi truyền 2 chiều cùng lúc.
    pub sending: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ReceiveProgressInfo {
    pub file_id: u64,
    pub sent: u64,
    pub total: u64,
    pub active: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ReceiveErrorInfo {
    pub file_id: u64,
    pub message: String,
}

/// Thông tin mạng P2P trong lời mời — Kotlin dùng để join group, không tự parse QR.
#[derive(Debug, Clone, uniffi::Record)]
pub struct InviteNetwork {
    pub group_ssid: Option<String>,
    pub group_passphrase: Option<String>,
    /// Băng tần nhóm (nếu biết) — Kotlin giới hạn quét đúng băng khi join.
    pub group_band: Option<BandFfi>,
}

/// Băng tần P2P — Kotlin map sang `WifiP2pConfig.GROUP_OWNER_BAND_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
#[allow(clippy::enum_variant_names)] // tên băng tần Wi-Fi chuẩn (2.4/5/6 GHz)
pub enum BandFfi {
    TwoGhz,
    FiveGhz,
    SixGhz,
}

impl From<LinkBand> for BandFfi {
    fn from(band: LinkBand) -> Self {
        match band {
            LinkBand::TwoGhz => Self::TwoGhz,
            LinkBand::FiveGhz => Self::FiveGhz,
            LinkBand::SixGhz => Self::SixGhz,
        }
    }
}

/// Toàn bộ trạng thái cho UI trong 1 lần gọi — thay cho nhiều luồng poll.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SessionState {
    pub phase: SessionPhaseFfi,
    pub sas: String,
    pub progress: Option<ProgressInfo>,
    pub receive_progress: Vec<ReceiveProgressInfo>,
    pub receive_errors: Vec<ReceiveErrorInfo>,
    pub incoming: Option<IncomingInfo>,
    pub completed: Vec<CompletedInfo>,
    pub error: Option<String>,
}

/// Pha phiên có kiểu — Kotlin so sánh enum, không so chuỗi dễ lệch khi Rust đổi tên.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SessionPhaseFfi {
    /// Chưa tạo phiên.
    Idle,
    /// Máy A đã có QR, đang chờ máy B quét.
    Hosting,
    /// Máy B đã nhận mã mời hợp lệ.
    QrScanned,
    Connecting,
    Verifying,
    Handshaking,
    SasPending,
    /// Đã ghép nối, sẵn sàng truyền file.
    Paired,
    Transferring,
    /// Phiên bị huỷ (SAS sai / người dùng huỷ).
    Cancelled,
    /// Chưa có phiên hoặc phiên đã đóng.
    Closed,
    /// Máy kia đã ngắt kết nối — UI phải hiện lỗi.
    Disconnected,
    /// Đang giữ lock nội bộ; lần poll sau sẽ có pha thật.
    Busy,
}

impl From<PairingState> for SessionPhaseFfi {
    fn from(state: PairingState) -> Self {
        match state {
            PairingState::Idle => Self::Idle,
            PairingState::InvitationReady => Self::Hosting,
            PairingState::QrScanned => Self::QrScanned,
            PairingState::Connecting => Self::Connecting,
            PairingState::Verifying => Self::Verifying,
            PairingState::Handshaking => Self::Handshaking,
            PairingState::SasPending => Self::SasPending,
            PairingState::Paired => Self::Paired,
            PairingState::Transferring => Self::Transferring,
            PairingState::Cancelled => Self::Cancelled,
            PairingState::Closed => Self::Closed,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CompletedInfo {
    pub file_id: u64,
    pub filename: String,
    pub size: u64,
    pub blake3: String,
    /// Thời gian truyền thực tế (ms), đo trong core sau khi nhận slot.
    pub duration_ms: u64,
}

/// Mã mời + hạn còn lại — UI máy A hiện QR và báo hết hạn đúng lúc.
#[derive(Debug, Clone, uniffi::Record)]
pub struct InviteInfo {
    pub payload: String,
    /// Giây còn lại trước khi mã hết hạn (0 = đã hết hạn).
    pub expires_in_secs: u64,
}

/// Mã QR quét được nhưng không dùng được — Kotlin hiện thông báo theo từng loại.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum InviteErrorFfi {
    #[error("mã QR đã hết hạn")]
    Expired,
    #[error("không phải mã ViShare")]
    NotVishare,
    #[error("mã QR bị hỏng")]
    Corrupt,
}

/// Kiểm tra mã vừa quét trước khi tạo session — lỗi có kiểu để UI dịch được.
#[uniffi::export]
pub fn check_invitation(payload: String) -> Result<(), InviteErrorFfi> {
    Invitation::decode(&payload, qr::unix_now())
        .map(|_| ())
        .map_err(|err| match err {
            QrError::Expired => InviteErrorFfi::Expired,
            QrError::WrongVersion(_) => InviteErrorFfi::NotVishare,
            _ => InviteErrorFfi::Corrupt,
        })
}

/// Lý do từ chối nhận file — Kotlin chọn giá trị, Rust gửi đúng enum protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RejectReasonFfi {
    Declined,
    Busy,
    InsufficientSpace,
    Unsupported,
}

impl From<RejectReasonFfi> for RejectReason {
    fn from(value: RejectReasonFfi) -> Self {
        match value {
            RejectReasonFfi::Declined => RejectReason::Declined,
            RejectReasonFfi::Busy => RejectReason::Busy,
            RejectReasonFfi::InsufficientSpace => RejectReason::InsufficientSpace,
            RejectReasonFfi::Unsupported => RejectReason::Unsupported,
        }
    }
}

fn incoming_info(file: IncomingFile) -> IncomingInfo {
    IncomingInfo {
        file_id: file.file_id,
        filename: file.filename,
        size: file.size,
    }
}

fn completed_info(file: Completed) -> CompletedInfo {
    CompletedInfo {
        file_id: file.file_id,
        filename: file.filename,
        size: file.size,
        blake3: hex(&file.blake3),
        duration_ms: u64::try_from(file.duration.as_millis()).unwrap_or(u64::MAX),
    }
}

enum Pairing {
    // Box để enum không phình theo HostSession (clippy::large_enum_variant).
    Host(Box<HostSession>),
    /// Máy B: đã có lời mời (đã quét QR), chưa kết nối.
    ClientReady {
        invitation: Invitation,
        device_name: String,
    },
}

struct Paired {
    sender: Sender,
    receiver: Arc<Receiver>,
    /// Giữ 1 clone để phát hiện máy kia ngắt kết nối (UI không được "nói dối" là còn kết nối).
    connection: Connection,
}

/// Bản sao lời mời đọc được cả khi `accept()` đang giữ lock pairing.
struct StoredInvite {
    payload: String,
    expires_at: u64,
}

#[derive(uniffi::Object)]
pub struct Session {
    runtime: &'static Runtime,
    /// Handle endpoint để `close()` hủy kết nối từ thread khác mà không cần lock pairing.
    endpoint: StdMutex<Option<Endpoint>>,
    pairing: AsyncMutex<Option<Pairing>>,
    paired: AsyncMutex<Option<Arc<Paired>>>,
    sas: StdMutex<Option<String>>,
    /// Tên máy kia (từ HELLO) — UI hiện "Đã kết nối với X".
    peer_name: StdMutex<Option<String>>,
    /// `file_id` tăng dần cho mỗi transfer máy này gửi: A dùng số lẻ, B dùng số chẵn
    /// để 2 chiều cùng lúc không đụng key trong `Control::pending` (đọc theo `file_id`).
    file_ids: AtomicU64,
    /// Yêu cầu nhận file đang chờ quyết định — [Self::snapshot] trả về cho UI.
    pending: StdMutex<Option<IncomingInfo>>,
    /// Lời mời của máy A — đọc không cần lock pairing (accept() giữ lock rất lâu).
    invite: StdMutex<Option<StoredInvite>>,
}

impl Session {
    fn new(
        runtime: &'static Runtime,
        endpoint: Option<Endpoint>,
        pairing: Option<Pairing>,
        first_file_id: u64,
    ) -> Self {
        Self {
            runtime,
            endpoint: StdMutex::new(endpoint),
            pairing: AsyncMutex::new(pairing),
            paired: AsyncMutex::new(None),
            sas: StdMutex::new(None),
            peer_name: StdMutex::new(None),
            file_ids: AtomicU64::new(first_file_id),
            pending: StdMutex::new(None),
            invite: StdMutex::new(None),
        }
    }

    fn runtime() -> Result<&'static Runtime, FfiError> {
        global_runtime().map_err(|err| FfiError::Runtime(err.to_string()))
    }

    fn next_file_id(&self) -> u64 {
        self.file_ids.fetch_add(2, Ordering::Relaxed)
    }

    fn paired_handle(&self) -> Result<Arc<Paired>, FfiError> {
        self.runtime
            .block_on(async { self.paired.lock().await.clone() })
            .ok_or_else(|| FfiError::InvalidArgument("session chưa ghép nối xong".into()))
    }

    fn endpoint_slot(&self) -> MutexGuard<'_, Option<Endpoint>> {
        self.endpoint.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sas_slot(&self) -> MutexGuard<'_, Option<String>> {
        self.sas.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn peer_name_slot(&self) -> MutexGuard<'_, Option<String>> {
        self.peer_name
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn seconds(timeout_secs: u32) -> Duration {
        Duration::from_secs(timeout_secs as u64)
    }

    /// Lưu connection + control stream đã ghép nối: dựng `Sender`/`Receiver` cho transfer.
    async fn finish_pairing(
        &self,
        endpoint: Endpoint,
        connection: Connection,
        send: SendStream,
        recv: RecvStream,
    ) {
        let control = transfer::Control::spawn(send, recv, connection.clone());
        let sender = Sender::new(connection.clone(), Arc::clone(&control));
        // Người nhận luôn hỏi người dùng trước khi ghi file (không auto-accept).
        let receiver = Receiver::start(connection.clone(), control, |_| Decision::Ask);
        *self.endpoint.lock().unwrap() = Some(endpoint);
        *self.paired.lock().await = Some(Arc::new(Paired {
            sender,
            receiver: Arc::new(receiver),
            connection,
        }));
    }
}

#[uniffi::export]
impl Session {
    /// Máy A: dựng endpoint server từ FD socket do Kotlin bind (thường `0.0.0.0`).
    ///
    /// `advertise_ip` là địa chỉ `p2p0` của A đưa vào lời mời; nếu `null`/rỗng thì
    /// dùng IP đã bind (chỉ đúng trên desktop/loopback).
    #[uniffi::constructor]
    pub fn host_from_fd(
        fd: i32,
        advertise_ip: Option<String>,
        device_name: String,
        group_ssid: Option<String>,
        group_passphrase: Option<String>,
        group_frequency_mhz: Option<u32>,
    ) -> Result<Arc<Self>, FfiError> {
        let advertise = match advertise_ip.as_deref() {
            None | Some("") => None,
            Some(ip) => Some(
                ip.parse::<IpAddr>()
                    .map_err(|_| FfiError::InvalidArgument(format!("IP không hợp lệ: {ip}")))?,
            ),
        };
        let frequency = group_frequency_mhz.filter(|mhz| *mhz > 0);
        let band = frequency.and_then(LinkBand::from_frequency_mhz);
        let credentials = match (group_ssid, group_passphrase) {
            (Some(ssid), Some(pass)) if !ssid.is_empty() && !pass.is_empty() => {
                Some(GroupCredentials {
                    ssid,
                    passphrase: pass,
                    band,
                })
            }
            (None, None) if frequency.is_none() => None,
            (None, None) => {
                return Err(FfiError::InvalidArgument(
                    "tần số nhóm cần đi cùng ssid/passphrase".into(),
                ));
            }
            _ => {
                return Err(FfiError::InvalidArgument(
                    "ssid/passphrase phải đi cùng nhau".into(),
                ));
            }
        };
        let runtime = Self::runtime()?;
        // Endpoint::new sinh driver task → cần ambient runtime context.
        let _enter = runtime.enter();
        let host = HostSession::from_fd(fd as RawFd, advertise, device_name, credentials)?;
        let endpoint = host.endpoint();
        let invite = StoredInvite {
            payload: host.invitation_payload(),
            expires_at: host.invitation().expires_at,
        };
        let session = Self::new(
            runtime,
            Some(endpoint),
            Some(Pairing::Host(Box::new(host))),
            1,
        );
        *session
            .invite
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(invite);
        Ok(Arc::new(session))
    }

    /// Máy B: giải mã payload vừa quét QR (đúng định dạng `vishare-pair.v1?...`).
    #[uniffi::constructor]
    pub fn client(payload: String, device_name: String) -> Result<Arc<Self>, FfiError> {
        let invitation = Invitation::decode(&payload, qr::unix_now())?;
        Ok(Arc::new(Self::new(
            Self::runtime()?,
            None,
            Some(Pairing::ClientReady {
                invitation,
                device_name,
            }),
            2,
        )))
    }

    /// Chuỗi đưa vào QR (máy A).
    pub fn invitation_payload(&self) -> Result<String, FfiError> {
        self.runtime.block_on(async {
            match self.pairing.lock().await.as_ref() {
                Some(Pairing::Host(host)) => Ok(host.invitation_payload()),
                _ => Err(FfiError::InvalidArgument("chỉ máy A có lời mời QR".into())),
            }
        })
    }

    /// Máy B: kết nối + bắt tay + HELLO/HELLO_ACK + xác nhận SAS ngầm → Paired.
    ///
    /// UX production: không bắt người dùng đối chiếu SAS rồi bấm xác nhận 2 phía —
    /// xác nhận chạy ngầm; vẫn hiển thị SAS để đối chiếu thủ công và hủy được bằng [Self::reject].
    pub fn connect(&self, timeout_secs: u32) -> Result<(), FfiError> {
        self.runtime.block_on(async {
            let mut guard = self.pairing.lock().await;
            let (invitation, device_name) = match guard.take() {
                Some(Pairing::ClientReady {
                    invitation,
                    device_name,
                }) => (invitation, device_name),
                Some(other) => {
                    *guard = Some(other);
                    return Err(FfiError::InvalidArgument("chỉ máy B được connect".into()));
                }
                None => return Err(FfiError::InvalidArgument("session đã đóng".into())),
            };
            let timeout = Self::seconds(timeout_secs);
            let mut client = ClientSession::connect(invitation, device_name, timeout).await?;
            *self.sas_slot() = client.sas().map(str::to_owned);
            *self.peer_name_slot() = client.peer_name().map(str::to_owned);
            client.confirm(timeout).await?;
            let endpoint = client.endpoint();
            *self.endpoint_slot() = Some(endpoint.clone());
            let (_ep, connection, send, recv) = client.into_transfer()?;
            drop(guard);
            self.finish_pairing(endpoint, connection, send, recv).await;
            Ok(())
        })
    }

    /// Máy A: chờ B kết nối + HELLO hợp lệ + xác nhận SAS ngầm → Paired.
    pub fn accept(&self, timeout_secs: u32) -> Result<(), FfiError> {
        self.runtime.block_on(async {
            let mut guard = self.pairing.lock().await;
            let timeout = Self::seconds(timeout_secs);
            match guard.take() {
                Some(Pairing::Host(mut host)) => {
                    host.accept(timeout).await?;
                    *self.sas_slot() = host.sas().map(str::to_owned);
                    *self.peer_name_slot() = host.peer_name().map(str::to_owned);
                    host.confirm(timeout).await?;
                    let endpoint = host.endpoint();
                    let (_ep, connection, send, recv) = host.into_transfer()?;
                    drop(guard);
                    self.finish_pairing(endpoint, connection, send, recv).await;
                    Ok(())
                }
                Some(other) => {
                    *guard = Some(other);
                    Err(FfiError::InvalidArgument("chỉ máy A được accept".into()))
                }
                None => Err(FfiError::InvalidArgument("session đã đóng".into())),
            }
        })
    }

    /// Thông tin mạng P2P trong lời mời (máy B, trước khi kết nối) — Kotlin dùng để
    /// join group; không tự parse payload QR ở Kotlin.
    pub fn invite_network(&self) -> Option<InviteNetwork> {
        self.runtime.block_on(async {
            match self.pairing.lock().await.as_ref() {
                Some(Pairing::ClientReady { invitation, .. }) => Some(InviteNetwork {
                    group_ssid: invitation.ssid.clone(),
                    group_passphrase: invitation.passphrase.clone(),
                    group_band: invitation.band.map(BandFfi::from),
                }),
                _ => None,
            }
        })
    }

    /// Số SAS dạng `"1234 5678"` để hiện lên màn hình cho người dùng đối chiếu.
    pub fn sas(&self) -> Result<String, FfiError> {
        self.sas_slot().clone().ok_or_else(|| {
            FfiError::InvalidArgument("chưa có SAS — hãy accept/connect trước".into())
        })
    }

    /// Tên máy kia (từ HELLO) — `None` khi chưa ghép nối. UI hiện "Đã kết nối với X".
    pub fn peer_name(&self) -> Option<String> {
        self.peer_name_slot().clone()
    }

    /// Pha phiên có kiểu để log/UI. Không bao giờ chặn: nếu đang bận thì trả [SessionPhaseFfi::Busy].
    pub fn state(&self) -> SessionPhaseFfi {
        match self.paired.try_lock() {
            Ok(guard) => {
                if let Some(paired) = guard.as_ref() {
                    // Máy kia đóng/ngắt → UI phải biết, không hiện "đã kết nối" mãi.
                    return if paired.connection.close_reason().is_some() {
                        SessionPhaseFfi::Disconnected
                    } else {
                        SessionPhaseFfi::Paired
                    };
                }
            }
            Err(_) => return SessionPhaseFfi::Busy,
        }
        match self.pairing.try_lock() {
            Ok(guard) => match guard.as_ref() {
                Some(Pairing::Host(host)) => host.state().into(),
                Some(Pairing::ClientReady { .. }) => SessionPhaseFfi::QrScanned,
                None => SessionPhaseFfi::Closed,
            },
            Err(_) => SessionPhaseFfi::Busy,
        }
    }

    /// Mã mời + hạn còn lại (máy A) — không lock pairing nên gọi được khi `accept()` đang chờ.
    pub fn invitation_info(&self) -> Result<InviteInfo, FfiError> {
        let store = self.invite.lock().unwrap_or_else(PoisonError::into_inner);
        let stored = store
            .as_ref()
            .ok_or_else(|| FfiError::InvalidArgument("chỉ máy A có lời mời QR".into()))?;
        Ok(InviteInfo {
            payload: stored.payload.clone(),
            expires_in_secs: stored.expires_at.saturating_sub(qr::unix_now()),
        })
    }

    /// Toàn bộ trạng thái UI trong 1 lần gọi (phase, SAS, progress, file đến, kết quả).
    ///
    /// Kết quả transfer trả về lần gọi này **bị tiêu** (drain) — UI xử lý rồi thôi.
    /// Yêu cầu nhận file đang chờ giữ nguyên cho tới khi [Self::accept_transfer]/[Self::reject_transfer].
    pub fn snapshot(&self) -> SessionState {
        let paired = self
            .runtime
            .block_on(async { self.paired.lock().await.clone() });
        let mut completed = Vec::new();
        let mut receive_errors = Vec::new();
        if let Some(p) = &paired {
            while let Some((file_id, result)) = p.receiver.try_next_result_with_id() {
                self.clear_pending(file_id);
                match result {
                    Ok(done) => {
                        completed.push(completed_info(done));
                    }
                    Err(err) => {
                        receive_errors.push(ReceiveErrorInfo {
                            file_id,
                            message: err.to_string(),
                        });
                    }
                }
            }
        }
        let incoming = {
            let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
            if pending.is_none() {
                *pending = paired
                    .as_ref()
                    .and_then(|p| p.receiver.try_next_request().map(incoming_info));
            }
            pending.clone()
        };
        let progress = paired.as_ref().and_then(|p| {
            let (name, sent, total) = p.sender.progress().snapshot();
            let (name, sent, total, sending) = if total > 0 {
                (name, sent, total, true)
            } else {
                let (name, sent, total) = p.receiver.progress().snapshot();
                (name, sent, total, false)
            };
            if total > 0 {
                Some(ProgressInfo {
                    filename: name,
                    sent,
                    total,
                    sending,
                })
            } else {
                None
            }
        });
        let receive_progress = paired
            .as_ref()
            .map(|p| {
                p.receiver
                    .progresses()
                    .into_iter()
                    .map(|(file_id, progress)| {
                        let (_, sent, total) = progress.snapshot();
                        ReceiveProgressInfo {
                            file_id,
                            sent,
                            total,
                            active: progress.is_active(),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        SessionState {
            phase: self.state(),
            sas: self.sas_slot().clone().unwrap_or_default(),
            progress,
            receive_progress,
            receive_errors,
            incoming,
            completed,
            error: None,
        }
    }

    fn clear_pending(&self, file_id: u64) {
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        if pending.as_ref().is_some_and(|info| info.file_id == file_id) {
            *pending = None;
        }
    }

    /// Người dùng bấm "Không khớp"/Huỷ → hủy ghép nối, đóng connection.
    ///
    /// Không chặn: giống [Self::close_session], dùng `try_lock` vì `accept()`/`connect()`
    /// đang giữ lock pairing trong lúc chờ mạng.
    pub fn reject(&self) -> Result<(), FfiError> {
        if let Ok(mut pairing) = self.pairing.try_lock()
            && let Some(Pairing::Host(mut host)) = pairing.take()
        {
            host.reject();
        }
        self.close_session();
        Ok(())
    }

    /// Đóng endpoint + connection, dọn trạng thái. Không chặn — gọi được khi đang accept.
    ///
    /// Tên `close_session` (không phải `close`) vì Kotlin `Disposable.close()` đã được
    /// UniFFI dùng để free object.
    pub fn close_session(&self) {
        if let Some(endpoint) = self.endpoint_slot().take() {
            endpoint.close(VarInt::from_u32(CLOSE_CODE), CLOSE_REASON);
        }
        if let Ok(mut paired) = self.paired.try_lock() {
            *paired = None;
        }
        if let Ok(mut pairing) = self.pairing.try_lock() {
            *pairing = None;
        }
    }

    /// Lấy các tin chat đang chờ để UI tiêu thụ mà không đổi cấu trúc snapshot hiện có.
    pub fn drain_chat(&self) -> Result<Vec<String>, FfiError> {
        let paired = self.paired_handle()?;
        Ok(self.runtime.block_on(paired.sender.drain_chat()))
    }

    /// Tiến độ transfer realtime (gửi hoặc nhận) để UI hiện tên file + %.
    pub fn progress(&self) -> Result<ProgressInfo, FfiError> {
        let paired = self.paired_handle()?;
        let (name, sent, total) = paired.sender.progress().snapshot();
        let (name, sent, total, sending) = if total > 0 {
            (name, sent, total, true)
        } else {
            let (name, sent, total) = paired.receiver.progress().snapshot();
            (name, sent, total, false)
        };
        Ok(ProgressInfo {
            filename: name,
            sent,
            total,
            sending,
        })
    }

    /// Gửi file: `fd` do Kotlin bàn giao (`detachFd`), `filename` là tên hiển thị.
    /// Chặn tới khi xong; trả về size + BLAKE3.
    pub fn request_transfer(&self, fd: i32, filename: String) -> Result<String, FfiError> {
        if fd < 0 {
            return Err(FfiError::InvalidArgument(
                "file descriptor không hợp lệ".into(),
            ));
        }
        // SAFETY: the caller transfers ownership even when the session is unavailable.
        let fd = unsafe { OwnedFd::from_raw_fd(fd as RawFd) };
        let file_id = self.next_file_id();
        let sender = self.paired_handle()?.sender.clone();
        let sent =
            self.runtime
                .block_on(sender.send_file_fd(file_id, fd.into_raw_fd(), filename))?;
        Ok(format!("size={} blake3={}", sent.size, hex(&sent.blake3)))
    }

    /// Người nhận: chờ 1 yêu cầu nhận file (trả `null` nếu hết thời gian).
    pub fn next_request(&self, timeout_secs: u32) -> Result<Option<IncomingInfo>, FfiError> {
        let paired = self.paired_handle()?;
        Ok(self
            .runtime
            .block_on(paired.receiver.next_request(Self::seconds(timeout_secs)))
            .map(incoming_info))
    }

    /// Người nhận: đồng ý nhận vào FD đích (Kotlin mở bằng SAF rồi `detachFd`).
    pub fn accept_transfer(&self, file_id: u64, fd: i32) -> Result<(), FfiError> {
        if fd < 0 {
            return Err(FfiError::InvalidArgument(
                "file descriptor không hợp lệ".into(),
            ));
        }
        // SAFETY: Kotlin đã detachFd, quyền sở hữu FD chuyển sang Rust kể cả khi accept lỗi.
        let target = Target::Fd(unsafe { OwnedFd::from_raw_fd(fd as RawFd) });
        let paired = self.paired_handle()?;
        paired
            .receiver
            .accept(file_id, target)
            .map_err(FfiError::from)?;
        self.clear_pending(file_id);
        Ok(())
    }

    /// Người nhận: từ chối với lý do.
    pub fn reject_transfer(&self, file_id: u64, reason: RejectReasonFfi) -> Result<(), FfiError> {
        let paired = self.paired_handle()?;
        paired
            .receiver
            .reject(file_id, reason.into())
            .map_err(FfiError::from)?;
        self.clear_pending(file_id);
        Ok(())
    }

    /// Chờ kết quả của một transfer (người nhận): `null` nếu chưa có trong `timeout`.
    pub fn wait_result(&self, timeout_secs: u32) -> Result<Option<CompletedInfo>, FfiError> {
        let paired = self.paired_handle()?;
        match self
            .runtime
            .block_on(paired.receiver.next(Self::seconds(timeout_secs)))
        {
            Some(Ok(done)) => Ok(Some(completed_info(done))),
            Some(Err(err)) => Err(err.into()),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod progress_tests;
#[cfg(test)]
mod tests;
