//! Object `Session` cho Kotlin: QR → QUIC → SAS → Paired → transfer theo FD.
//!
//! Mọi hàm đều **blocking** — Kotlin gọi từ executor (giống API PoC `api.rs`).
//! Mỗi `Session` có một tokio runtime riêng để drive quinn; các thao tác dài
//! (accept/connect/transfer) giữ lock của chính nó, không chặn `close()`.
//!
//! shortcut: blocking + poll (`next_request`/`wait_result`) thay vì `async fn` +
//! foreign trait `SessionListener` — đủ cho MVP; thêm listener khi cần progress real-time.

use std::net::IpAddr;
use std::os::fd::RawFd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard, PoisonError};
use std::time::Duration;

use quinn::{Connection, Endpoint, RecvStream, SendStream, VarInt};
use tokio::runtime::Runtime;
use tokio::sync::Mutex as AsyncMutex;

use vishare_core::identity::hex;
use vishare_core::pairing::qr::{self, Invitation};
use vishare_core::pairing::{ClientSession, HostSession};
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
    pub blake3: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ProgressInfo {
    pub filename: String,
    pub sent: u64,
    pub total: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CompletedInfo {
    pub file_id: u64,
    pub filename: String,
    pub size: u64,
    pub blake3: String,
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
        blake3: hex(&file.blake3),
    }
}

fn completed_info(file: Completed) -> CompletedInfo {
    CompletedInfo {
        file_id: file.file_id,
        filename: file.filename,
        size: file.size,
        blake3: hex(&file.blake3),
    }
}

enum Pairing {
    Host(HostSession),
    /// Máy B: đã có lời mời (đã quét QR), chưa kết nối.
    ClientReady {
        invitation: Invitation,
        device_name: String,
    },
    Client(ClientSession),
}

struct Paired {
    sender: Sender,
    receiver: Arc<Receiver>,
}

#[derive(uniffi::Object)]
pub struct Session {
    runtime: Arc<Runtime>,
    /// Handle endpoint để `close()` hủy kết nối từ thread khác mà không cần lock pairing.
    endpoint: StdMutex<Option<Endpoint>>,
    pairing: AsyncMutex<Option<Pairing>>,
    paired: AsyncMutex<Option<Arc<Paired>>>,
    sas: StdMutex<Option<String>>,
    /// `file_id` tăng dần cho mỗi transfer B gửi (A dùng đúng id B khai báo).
    file_ids: AtomicU64,
}

impl Session {
    fn new(
        runtime: Arc<Runtime>,
        endpoint: Option<Endpoint>,
        pairing: Option<Pairing>,
    ) -> Self {
        Self {
            runtime,
            endpoint: StdMutex::new(endpoint),
            pairing: AsyncMutex::new(pairing),
            paired: AsyncMutex::new(None),
            sas: StdMutex::new(None),
            file_ids: AtomicU64::new(0),
        }
    }

    fn runtime() -> Result<Arc<Runtime>, FfiError> {
        Ok(Arc::new(
            Runtime::new().map_err(|err| FfiError::Runtime(err.to_string()))?,
        ))
    }

    fn next_file_id(&self) -> u64 {
        self.file_ids.fetch_add(1, Ordering::Relaxed) + 1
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
        let control = transfer::Control::spawn(send, recv);
        let sender = Sender::new(connection.clone(), Arc::clone(&control));
        // Người nhận luôn hỏi người dùng trước khi ghi file (không auto-accept).
        let receiver = Receiver::start(connection, control, |_| Decision::Ask);
        *self.endpoint.lock().unwrap() = Some(endpoint);
        *self.paired.lock().await = Some(Arc::new(Paired {
            sender,
            receiver: Arc::new(receiver),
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
    ) -> Result<Arc<Self>, FfiError> {
        let advertise = match advertise_ip.as_deref() {
            None | Some("") => None,
            Some(ip) => Some(ip.parse::<IpAddr>().map_err(|_| {
                FfiError::InvalidArgument(format!("IP không hợp lệ: {ip}"))
            })?),
        };
        let runtime = Self::runtime()?;
        // Endpoint::new sinh driver task → cần ambient runtime context.
        let _enter = runtime.enter();
        let host = HostSession::from_fd(fd as RawFd, advertise, device_name)?;
        let endpoint = host.endpoint();
        Ok(Arc::new(Self::new(
            runtime,
            Some(endpoint),
            Some(Pairing::Host(host)),
        )))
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

    /// Máy B: kết nối + bắt tay + HELLO/HELLO_ACK; trả về kèm SAS.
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
                    return Err(FfiError::InvalidArgument(
                        "chỉ máy B được connect".into(),
                    ));
                }
                None => return Err(FfiError::InvalidArgument("session đã đóng".into())),
            };
            let client = ClientSession::connect(
                invitation,
                device_name,
                Self::seconds(timeout_secs),
            )
            .await?;
            *self.sas_slot() = client.sas().map(str::to_owned);
            *self.endpoint_slot() = Some(client.endpoint());
            *guard = Some(Pairing::Client(client));
            Ok(())
        })
    }

    /// Máy A: chờ máy B kết nối + HELLO hợp lệ; trả về kèm SAS.
    pub fn accept(&self, timeout_secs: u32) -> Result<(), FfiError> {
        self.runtime.block_on(async {
            let mut guard = self.pairing.lock().await;
            let host = match guard.as_mut() {
                Some(Pairing::Host(host)) => host,
                _ => return Err(FfiError::InvalidArgument("chỉ máy A được accept".into())),
            };
            host.accept(Self::seconds(timeout_secs)).await?;
            *self.sas_slot() = host.sas().map(str::to_owned);
            Ok(())
        })
    }

    /// Số SAS dạng `"1234 5678"` để hiện lên màn hình cho người dùng đối chiếu.
    pub fn sas(&self) -> Result<String, FfiError> {
        self.sas_slot()
            .clone()
            .ok_or_else(|| FfiError::InvalidArgument("chưa có SAS — hãy accept/connect trước".into()))
    }

    /// Trạng thái dạng chuỗi để log/UI. Không bao giờ chặn: nếu đang bận thì trả `"Busy"`.
    pub fn state(&self) -> String {
        match self.paired.try_lock() {
            Ok(guard) if guard.is_some() => return "Paired".into(),
            Err(_) => return "Busy".into(),
            _ => {}
        }
        match self.pairing.try_lock() {
            Ok(guard) => match guard.as_ref() {
                Some(Pairing::Host(host)) => format!("{:?}", host.state()),
                Some(Pairing::Client(client)) => format!("{:?}", client.state()),
                Some(Pairing::ClientReady { .. }) => "QrScanned".into(),
                None => "Closed".into(),
            },
            Err(_) => "Busy".into(),
        }
    }

    /// Hai bên cùng bấm "Khớp" → Paired, sẵn sàng transfer.
    pub fn confirm(&self, timeout_secs: u32) -> Result<(), FfiError> {
        self.runtime.block_on(async {
            let mut guard = self.pairing.lock().await;
            match guard.take() {
                Some(Pairing::Host(mut host)) => {
                    host.confirm(Self::seconds(timeout_secs)).await?;
                    *self.sas_slot() = host.sas().map(str::to_owned);
                    let endpoint = host.endpoint();
                    let (_ep, connection, send, recv) = host.into_transfer()?;
                    drop(guard);
                    self.finish_pairing(endpoint, connection, send, recv).await;
                    Ok(())
                }
                Some(Pairing::Client(mut client)) => {
                    client.confirm(Self::seconds(timeout_secs)).await?;
                    *self.sas_slot() = client.sas().map(str::to_owned);
                    let endpoint = client.endpoint();
                    let (_ep, connection, send, recv) = client.into_transfer()?;
                    drop(guard);
                    self.finish_pairing(endpoint, connection, send, recv).await;
                    Ok(())
                }
                Some(other) => {
                    *guard = Some(other);
                    Err(FfiError::InvalidArgument(
                        "session chưa sẵn sàng xác nhận".into(),
                    ))
                }
                None => Err(FfiError::InvalidArgument("session đã đóng".into())),
            }
        })
    }

    /// Người dùng bấm "Không khớp" → hủy pairing, đóng connection.
    pub fn reject(&self) -> Result<(), FfiError> {
        let pairing = self
            .runtime
            .block_on(async { self.pairing.lock().await.take() });
        match pairing {
            Some(Pairing::Host(mut host)) => host.reject(),
            Some(Pairing::Client(mut client)) => client.reject(),
            _ => {}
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

    /// Tiến độ transfer realtime (gửi hoặc nhận) để UI hiện tên file + %.
    pub fn progress(&self) -> Result<ProgressInfo, FfiError> {
        let paired = self.paired_handle()?;
        let (name, sent, total) = paired.sender.progress().snapshot();
        let (name, sent, total) = if total > 0 {
            (name, sent, total)
        } else {
            paired.receiver.progress().snapshot()
        };
        Ok(ProgressInfo { filename: name, sent, total })
    }

    /// Gửi file: `fd` do Kotlin bàn giao (`detachFd`), `filename` là tên hiển thị.
    /// Chặn tới khi xong; trả về size + BLAKE3.
    pub fn request_transfer(&self, fd: i32, filename: String) -> Result<String, FfiError> {
        let file_id = self.next_file_id();
        let sender = self.paired_handle()?.sender.clone();
        let sent = self
            .runtime
            .block_on(sender.send_file_fd(file_id, fd as RawFd, filename))?;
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
        let paired = self.paired_handle()?;
        paired
            .receiver
            .accept(file_id, Target::Fd(fd as RawFd))
            .map_err(FfiError::from)
    }

    /// Người nhận: từ chối với lý do.
    pub fn reject_transfer(&self, file_id: u64, reason: RejectReasonFfi) -> Result<(), FfiError> {
        let paired = self.paired_handle()?;
        paired
            .receiver
            .reject(file_id, reason.into())
            .map_err(FfiError::from)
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
mod tests;
#[cfg(test)]
mod progress_tests;
