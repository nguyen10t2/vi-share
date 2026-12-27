//! Transfer engine: control stream + 1 uni stream/file, BLAKE3 incremental
//! (`docs/architecture.md` §3–4).
//!
//! Data stream = `[u64 LE file_id][raw bytes]` — prefix nhỏ để nhiều file song song
//! không lẫn stream (QUIC uni stream không mang id).

mod error;
mod progress;
mod receiver;

pub use error::TransferError;
pub use progress::TransferProgress;
pub use receiver::Receiver;

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::os::fd::{FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use quinn::{Connection, RecvStream, SendStream};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::protocol::{self, Msg, RejectReason};

pub const DATA_CHUNK: usize = 256 * 1024;
pub const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
pub const COMPLETE_TIMEOUT: Duration = Duration::from_secs(30);
// Older peers still wait only 30 seconds for finalization.
const FINALIZATION_TIMEOUT: Duration = Duration::from_secs(600);
const FILE_ID_LEN: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completed {
    pub file_id: u64,
    pub filename: String,
    pub size: u64,
    pub blake3: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingFile {
    pub file_id: u64,
    pub filename: String,
    pub size: u64,
}

/// Nơi ghi file nhận được: đường dẫn hoặc FD bàn giao từ Android (SAF).
pub enum Target {
    Path(PathBuf),
    /// OwnedFd bàn giao từ Kotlin (`detachFd`) — tự đóng ở mọi nhánh lỗi, kể cả khi chưa mở File.
    Fd(OwnedFd),
    /// Finalize verified data before acknowledging the transfer.
    Finalize(OwnedFd, Box<dyn FnOnce() -> std::io::Result<()> + Send>),
    /// The callback must check cancellation before publishing its destination.
    FinalizeCancellable(
        OwnedFd,
        Box<dyn FnOnce(Arc<AtomicBool>) -> std::io::Result<()> + Send>,
    ),
}

impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Path(path) => f.debug_tuple("Path").field(path).finish(),
            Self::Fd(fd) => f.debug_tuple("Fd").field(fd).finish(),
            Self::Finalize(fd, _) => f.debug_tuple("Finalize").field(fd).finish(),
            Self::FinalizeCancellable(fd, _) => {
                f.debug_tuple("FinalizeCancellable").field(fd).finish()
            }
        }
    }
}

#[derive(Debug)]
pub enum Decision {
    Accept(Target),
    Reject(RejectReason),
    /// Hỏi người dùng trước khi nhận — request được đẩy ra `Receiver::next_request`.
    Ask,
}

/// Control stream dùng chung: ghi tuần tự, đọc nền và route message theo `file_id`.
pub struct Control {
    send: Mutex<SendStream>,
    incoming: Mutex<mpsc::Receiver<Msg>>,
    pending: Arc<StdMutex<HashMap<u64, mpsc::Sender<Msg>>>>,
    cancels: Arc<StdMutex<HashMap<u64, Arc<AtomicBool>>>>,
}

impl Control {
    pub fn spawn(send: SendStream, recv: RecvStream) -> Arc<Self> {
        let (incoming_tx, incoming_rx) = mpsc::channel(32);
        let pending: Arc<StdMutex<HashMap<u64, mpsc::Sender<Msg>>>> =
            Arc::new(StdMutex::new(HashMap::new()));
        let cancels: Arc<StdMutex<HashMap<u64, Arc<AtomicBool>>>> =
            Arc::new(StdMutex::new(HashMap::new()));

        let reader_pending = Arc::clone(&pending);
        let reader_cancels = Arc::clone(&cancels);
        tokio::spawn(async move {
            let mut recv = recv;
            while let Ok(msg) = protocol::read_message(&mut recv).await {
                if let Msg::TransferCancel { file_id } = &msg {
                    if let Some(flag) = reader_cancels.lock().unwrap().get(file_id) {
                        flag.store(true, Ordering::Relaxed);
                    }
                    let sender = reader_pending.lock().unwrap().get(file_id).cloned();
                    if let Some(sender) = sender {
                        let _ = sender.try_send(msg);
                    }
                    continue;
                }
                if let Some(file_id) = msg.file_id() {
                    let sender = reader_pending.lock().unwrap().get(&file_id).cloned();
                    if let Some(sender) = sender {
                        let _ = sender.send(msg).await;
                        continue;
                    }
                }
                if incoming_tx.send(msg).await.is_err() {
                    break;
                }
            }
        });

        Arc::new(Self {
            send: Mutex::new(send),
            incoming: Mutex::new(incoming_rx),
            pending,
            cancels,
        })
    }

    pub async fn send(&self, msg: &Msg) -> Result<(), TransferError> {
        let mut send = self.send.lock().await;
        protocol::write_message(&mut send, msg).await?;
        Ok(())
    }

    pub async fn next_incoming(&self) -> Option<Msg> {
        self.incoming.lock().await.recv().await
    }

    fn register(&self, file_id: u64) -> mpsc::Receiver<Msg> {
        let (tx, rx) = mpsc::channel(8);
        self.pending.lock().unwrap().insert(file_id, tx);
        rx
    }

    fn register_cancel(&self, file_id: u64) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        self.cancels
            .lock()
            .unwrap()
            .insert(file_id, Arc::clone(&flag));
        flag
    }

    fn unregister(&self, file_id: u64) {
        self.pending.lock().unwrap().remove(&file_id);
        self.cancels.lock().unwrap().remove(&file_id);
    }
}

#[derive(Clone)]
pub struct Sender {
    connection: Connection,
    control: Arc<Control>,
    progress: TransferProgress,
}

impl Sender {
    pub fn new(connection: Connection, control: Arc<Control>) -> Self {
        Self {
            connection,
            control,
            progress: TransferProgress::default(),
        }
    }

    pub fn progress(&self) -> TransferProgress {
        self.progress.clone()
    }

    /// Dùng chung bộ đếm với Receiver để FFI có 1 nguồn progress duy nhất.
    pub fn share_progress(&mut self, progress: TransferProgress) {
        self.progress = progress;
    }

    pub async fn send_file(
        &self,
        file_id: u64,
        path: impl AsRef<Path>,
    ) -> Result<Completed, TransferError> {
        let path = path.as_ref();
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| TransferError::InvalidFilename(path.display().to_string()))?
            .to_owned();
        let file = File::open(path)?;
        let result = self.send_file_stream(file_id, filename, file).await;
        self.control.unregister(file_id);
        result
    }

    /// Gửi nội dung của FD bàn giao từ Android (Kotlin đã `detachFd`).
    /// `filename` là tên hiển thị (đã được validate), không lấy từ FD.
    pub async fn send_file_fd(
        &self,
        file_id: u64,
        fd: RawFd,
        filename: impl Into<String>,
    ) -> Result<Completed, TransferError> {
        // SAFETY: quyền sở hữu FD chuyển sang Rust; File drop = đóng FD đúng 1 lần.
        let file = unsafe { File::from_raw_fd(fd) };
        let result = self.send_file_stream(file_id, filename.into(), file).await;
        self.control.unregister(file_id);
        result
    }

    /// Hủy transfer đang chạy; bên nhận dừng ghi ngay chunk kế tiếp.
    pub async fn cancel(&self, file_id: u64) -> Result<(), TransferError> {
        if let Some(flag) = self.control.cancels.lock().unwrap().get(&file_id) {
            flag.store(true, Ordering::Relaxed);
        }
        if let Some(sender) = self.control.pending.lock().unwrap().get(&file_id) {
            let _ = sender.try_send(Msg::TransferCancel { file_id });
        }
        self.control.send(&Msg::TransferCancel { file_id }).await
    }

    async fn cancel_with_deadline(&self, file_id: u64, deadline: Duration) {
        if tokio::time::timeout(deadline, self.cancel(file_id))
            .await
            .is_err()
        {
            // A timed-out frame may be partially written; never reuse this connection.
            self.connection
                .close(0u32.into(), b"control write timed out");
        }
    }

    async fn send_file_stream(
        &self,
        file_id: u64,
        filename: String,
        file: File,
    ) -> Result<Completed, TransferError> {
        if !protocol::is_safe_filename(&filename) {
            return Err(TransferError::InvalidFilename(filename));
        }
        let size = file.metadata()?.len();
        self.progress.begin(&filename, size);
        // Không hash trước: hash trong lúc gửi (file chỉ đọc 1 lần, không chặn truyền).
        // I/O async (tokio::fs) để không chặn worker — đọc chunk nào gửi chunk đấy.
        let mut file = tokio::fs::File::from_std(file);

        let mut responses = self.control.register(file_id);
        let cancel = self.control.register_cancel(file_id);

        self.control
            .send(&Msg::TransferRequest {
                file_id,
                filename: filename.clone(),
                size,
            })
            .await?;

        let decision = tokio::time::timeout(RESPONSE_TIMEOUT, responses.recv())
            .await
            .map_err(|_| TransferError::Timeout(RESPONSE_TIMEOUT))?
            .ok_or(TransferError::Closed)?;
        match decision {
            Msg::TransferAccept { .. } => {}
            Msg::TransferReject { reason, .. } => return Err(TransferError::Rejected(reason)),
            Msg::TransferCancel { .. } => return Err(TransferError::Cancelled),
            other => {
                return Err(TransferError::UnexpectedMessage(format!("{other:?}")));
            }
        }

        self.control
            .send(&Msg::FileMetadata {
                file_id,
                filename: filename.clone(),
                size,
            })
            .await?;

        let mut send = self
            .connection
            .open_uni()
            .await
            .map_err(|err| TransferError::Quinn(err.to_string()))?;
        send.write_all(&file_id.to_le_bytes())
            .await
            .map_err(|err| TransferError::Quinn(err.to_string()))?;

        let mut hasher = blake3::Hasher::new();
        let mut buffer = vec![0u8; DATA_CHUNK];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(TransferError::Cancelled);
            }
            let read = file.read(&mut buffer).await?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            send.write_all(&buffer[..read])
                .await
                .map_err(|err| TransferError::Quinn(err.to_string()))?;
            self.progress.add(read as u64);
        }
        send.finish()
            .map_err(|err| TransferError::Quinn(err.to_string()))?;

        // Digest tính trong lúc gửi — đối chiếu với bên nhận qua `FileComplete`.
        let actual = *hasher.finalize().as_bytes();
        self.control
            .send(&Msg::FileComplete {
                file_id,
                blake3: actual,
            })
            .await?;

        // Chờ người nhận verify xong mới báo Done — digest sai phía nhận không bị che thành công.
        let done = match tokio::time::timeout(FINALIZATION_TIMEOUT, responses.recv()).await {
            Ok(response) => response.ok_or(TransferError::Closed)?,
            Err(_) => {
                self.cancel_with_deadline(file_id, Duration::from_secs(1))
                    .await;
                return Err(TransferError::Timeout(FINALIZATION_TIMEOUT));
            }
        };
        if cancel.load(Ordering::Relaxed) {
            return Err(TransferError::Cancelled);
        }
        match done {
            Msg::TransferDone { file_id: id } if id == file_id => {}
            Msg::TransferCancel { .. } => return Err(TransferError::Cancelled),
            other => return Err(TransferError::UnexpectedMessage(format!("{other:?}"))),
        }

        Ok(Completed {
            file_id,
            filename,
            size,
            blake3: actual,
        })
    }
}

#[cfg(test)]
mod tests;
