//! Transfer engine: control stream + 1 uni stream/file, BLAKE3 incremental
//! (`docs/architecture.md` §3–4).
//!
//! Data stream = `[u64 LE file_id][raw bytes]` — prefix nhỏ để nhiều file song song
//! không lẫn stream (QUIC uni stream không mang id).

mod error;

pub use error::TransferError;

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::{FromRawFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use quinn::{Connection, RecvStream, SendStream};
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::protocol::{self, Msg, RejectReason};

pub const DATA_CHUNK: usize = 64 * 1024;
pub const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
pub const COMPLETE_TIMEOUT: Duration = Duration::from_secs(30);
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
    pub blake3: [u8; 32],
}

/// Nơi ghi file nhận được: đường dẫn hoặc FD bàn giao từ Android (SAF).
#[derive(Debug, Clone)]
pub enum Target {
    Path(PathBuf),
    /// FD sở hữu bởi bên gọi (Kotlin đã `detachFd`); Rust đóng đúng 1 lần khi drop.
    Fd(RawFd),
}

#[derive(Debug, Clone)]
pub enum Decision {
    Accept(Target),
    Reject(RejectReason),
    /// Hỏi người dùng trước khi nhận — request được đẩy ra `Receiver::next_request`.
    Ask,
}

/// Câu trả lời của người dùng cho một transfer đang chờ.
enum Answer {
    Accept(Target),
    Reject(RejectReason),
}

/// Chờ người dùng bấm Accept tối đa 120s (`docs/pairing-protocol.md`: timeout SAS 120s).
const ANSWER_TIMEOUT: Duration = Duration::from_secs(120);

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

/// Tiến độ transfer realtime — Rust ghi, FFI đọc, Kotlin poll mỗi 300ms.
#[derive(Clone, Default)]
pub struct TransferProgress {
    inner: Arc<ProgressInner>,
}

struct ProgressInner {
    sent: AtomicU64,
    total: AtomicU64,
    name: std::sync::Mutex<String>,
}

impl Default for ProgressInner {
    fn default() -> Self {
        Self {
            sent: AtomicU64::new(0),
            total: AtomicU64::new(0),
            name: std::sync::Mutex::new(String::new()),
        }
    }
}

impl TransferProgress {
    pub fn begin(&self, filename: &str, total: u64) {
        self.inner.sent.store(0, Ordering::Relaxed);
        self.inner.total.store(total, Ordering::Relaxed);
        *self.inner.name.lock().unwrap() = filename.to_owned();
    }

    pub fn add(&self, bytes: u64) {
        self.inner.sent.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> (String, u64, u64) {
        (
            self.inner.name.lock().unwrap().clone(),
            self.inner.sent.load(Ordering::Relaxed),
            self.inner.total.load(Ordering::Relaxed),
        )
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
        self.control.send(&Msg::TransferCancel { file_id }).await
    }

    async fn send_file_stream(
        &self,
        file_id: u64,
        filename: String,
        mut file: File,
    ) -> Result<Completed, TransferError> {
        if !protocol::is_safe_filename(&filename) {
            return Err(TransferError::InvalidFilename(filename));
        }
        let size = file.metadata()?.len();
        self.progress.begin(&filename, size);
        let digest = hash_reader(&mut file)?;
        file.seek(SeekFrom::Start(0))?;

        let mut responses = self.control.register(file_id);
        let cancel = self.control.register_cancel(file_id);

        self.control
            .send(&Msg::TransferRequest {
                file_id,
                filename: filename.clone(),
                size,
                blake3: digest,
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
                blake3: digest,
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
            let read = file.read(&mut buffer)?;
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

        let actual = *hasher.finalize().as_bytes();
        if actual != digest {
            return Err(TransferError::DigestMismatch);
        }
        self.control
            .send(&Msg::FileComplete {
                file_id,
                blake3: actual,
            })
            .await?;

        Ok(Completed {
            file_id,
            filename,
            size,
            blake3: actual,
        })
    }
}

pub struct Receiver {
    outcomes: Mutex<mpsc::Receiver<Result<Completed, TransferError>>>,
    requests: Mutex<mpsc::Receiver<IncomingFile>>,
    answers: Arc<StdMutex<HashMap<u64, oneshot::Sender<Answer>>>>,
    control_task: JoinHandle<()>,
    accept_task: JoinHandle<()>,
    progress: TransferProgress,
}

impl Receiver {
    pub fn progress(&self) -> TransferProgress {
        self.progress.clone()
    }

    /// Tự động quyết định theo `decide` (desktop/test) hoặc hỏi người dùng khi `decide = |_| Decision::Ask`.
    pub fn start<F>(connection: Connection, control: Arc<Control>, decide: F) -> Self
    where
        F: Fn(&IncomingFile) -> Decision + Send + 'static,
    {
        let (outcomes_tx, outcomes) = mpsc::channel(16);
        let (requests_tx, requests) = mpsc::channel(16);
        let answers: Arc<StdMutex<HashMap<u64, oneshot::Sender<Answer>>>> =
            Arc::new(StdMutex::new(HashMap::new()));
        let streams: Arc<StdMutex<HashMap<u64, mpsc::Sender<RecvStream>>>> =
            Arc::new(StdMutex::new(HashMap::new()));
        let progress = TransferProgress::default();

        let accept_task = {
            let connection = connection.clone();
            let streams = Arc::clone(&streams);
            tokio::spawn(async move {
                while let Ok(mut recv) = connection.accept_uni().await {
                    let mut id = [0u8; FILE_ID_LEN];
                    if recv.read_exact(&mut id).await.is_err() {
                        continue;
                    }
                    let file_id = u64::from_le_bytes(id);
                    let sender = streams.lock().unwrap().get(&file_id).cloned();
                    if let Some(sender) = sender {
                        let _ = sender.send(recv).await;
                    }
                }
            })
        };

        let control_task = {
            let control = Arc::clone(&control);
            let outcomes = outcomes_tx.clone();
            let answers = Arc::clone(&answers);
            let streams = Arc::clone(&streams);
            let progress = progress.clone();
            tokio::spawn(async move {
                while let Some(msg) = control.next_incoming().await {
                    let Msg::TransferRequest {
                        file_id,
                        filename,
                        size,
                        blake3,
                    } = msg
                    else {
                        continue;
                    };
                    let incoming = IncomingFile {
                        file_id,
                        filename,
                        size,
                        blake3,
                    };

                    // Quyết định sẵn (desktop) → trả lời luôn; Ask → đẩy ra hàng đợi cho UI.
                    let (answer_tx, answer_rx) = oneshot::channel();
                    match decide(&incoming) {
                        Decision::Accept(target) => {
                            let _ = answer_tx.send(Answer::Accept(target));
                        }
                        Decision::Reject(reason) => {
                            let _ = answer_tx.send(Answer::Reject(reason));
                        }
                        Decision::Ask => {
                            answers.lock().unwrap().insert(file_id, answer_tx);
                            let _ = requests_tx.send(incoming.clone()).await;
                        }
                    }

                    let out = outcomes.clone();
                    let control = Arc::clone(&control);
                    let streams = Arc::clone(&streams);
                    let answers = Arc::clone(&answers);
                    let progress = progress.clone();
                    tokio::spawn(async move {
                        let result =
                            resolve(control, streams, incoming, answer_rx, answers, progress).await;
                        let _ = out.send(result).await;
                    });
                }
            })
        };

        Self {
            outcomes: Mutex::new(outcomes),
            requests: Mutex::new(requests),
            answers,
            control_task,
            accept_task,
            progress,
        }
    }

    /// Không chặn: lấy 1 yêu cầu nếu có — cho UI poll qua `snapshot()`.
    pub fn try_next_request(&self) -> Option<IncomingFile> {
        self.requests.try_lock().ok()?.try_recv().ok()
    }

    /// Không chặn: lấy 1 kết quả transfer nếu có — cho UI poll qua `snapshot()`.
    pub fn try_next_result(&self) -> Option<Result<Completed, TransferError>> {
        self.outcomes.try_lock().ok()?.try_recv().ok()
    }

    /// Chỉ dành cho luồng hỏi người dùng: chờ tối đa `timeout` một `TransferRequest`.
    pub async fn next_request(&self, timeout: Duration) -> Option<IncomingFile> {
        tokio::time::timeout(timeout, self.requests.lock().await.recv())
            .await
            .ok()
            .flatten()
    }

    /// Người dùng đồng ý nhận vào `target` (đường dẫn hoặc FD Android).
    pub fn accept(&self, file_id: u64, target: Target) -> Result<(), TransferError> {
        let sender = self
            .answers
            .lock()
            .unwrap()
            .remove(&file_id)
            .ok_or(TransferError::Closed)?;
        let _ = sender.send(Answer::Accept(target));
        Ok(())
    }

    pub fn reject(&self, file_id: u64, reason: RejectReason) -> Result<(), TransferError> {
        let sender = self
            .answers
            .lock()
            .unwrap()
            .remove(&file_id)
            .ok_or(TransferError::Closed)?;
        let _ = sender.send(Answer::Reject(reason));
        Ok(())
    }

    /// Kết quả đã hoàn tất của một transfer (ok hoặc lỗi) — chờ tối đa `timeout`.
    pub async fn next(&self, timeout: Duration) -> Option<Result<Completed, TransferError>> {
        tokio::time::timeout(timeout, self.outcomes.lock().await.recv())
            .await
            .ok()
            .flatten()
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        self.control_task.abort();
        self.accept_task.abort();
        // Hủy mọi lời mời đang chờ người dùng → task nhận trả lỗi ngay, không treo 120s.
        self.answers.lock().unwrap().clear();
    }
}

/// Đợi quyết định của người dùng/chính sách, rồi chạy 1 transfer tới cùng.
async fn resolve(
    control: Arc<Control>,
    streams: Arc<StdMutex<HashMap<u64, mpsc::Sender<RecvStream>>>>,
    incoming: IncomingFile,
    answer_rx: oneshot::Receiver<Answer>,
    answers: Arc<StdMutex<HashMap<u64, oneshot::Sender<Answer>>>>,
    progress: TransferProgress,
) -> Result<Completed, TransferError> {
    let file_id = incoming.file_id;
    let result = match tokio::time::timeout(ANSWER_TIMEOUT, answer_rx).await {
        Ok(Ok(Answer::Accept(target))) => {
            receive_after_accept(control, streams, incoming, target, progress.clone()).await
        }
        Ok(Ok(Answer::Reject(reason))) => {
            let _ = control.send(&Msg::TransferReject { file_id, reason }).await;
            Err(TransferError::Rejected(reason))
        }
        // Sender bị drop = Receiver đã hủy → coi như đóng.
        Ok(Err(_)) => Err(TransferError::Closed),
        Err(_) => Err(TransferError::Timeout(ANSWER_TIMEOUT)),
    };
    answers.lock().unwrap().remove(&file_id);
    result
}

async fn receive_after_accept(
    control: Arc<Control>,
    streams: Arc<StdMutex<HashMap<u64, mpsc::Sender<RecvStream>>>>,
    incoming: IncomingFile,
    target: Target,
    progress: TransferProgress,
) -> Result<Completed, TransferError> {
    let file_id = incoming.file_id;
    if !protocol::is_safe_filename(&incoming.filename) {
        let _ = control
            .send(&Msg::TransferReject {
                file_id,
                reason: RejectReason::Unsupported,
            })
            .await;
        return Err(TransferError::InvalidFilename(incoming.filename));
    }

    let meta_rx = control.register(file_id);
    let cancel = control.register_cancel(file_id);
    let (stream_tx, stream_rx) = mpsc::channel(1);
    streams.lock().unwrap().insert(file_id, stream_tx);

    control.send(&Msg::TransferAccept { file_id }).await?;

    let result = receive_one(incoming, meta_rx, stream_rx, cancel, target, progress).await;
    streams.lock().unwrap().remove(&file_id);
    control.unregister(file_id);
    result
}

async fn receive_one(
    incoming: IncomingFile,
    mut meta_rx: mpsc::Receiver<Msg>,
    mut stream_rx: mpsc::Receiver<RecvStream>,
    cancel: Arc<AtomicBool>,
    target: Target,
    progress: TransferProgress,
) -> Result<Completed, TransferError> {
    let file_id = incoming.file_id;

    let metadata = tokio::time::timeout(RESPONSE_TIMEOUT, async {
        loop {
            match meta_rx.recv().await {
                Some(Msg::FileMetadata {
                    file_id: id,
                    filename,
                    size,
                    blake3,
                }) if id == file_id => return Ok((filename, size, blake3)),
                Some(_) => continue,
                None => return Err(TransferError::Closed),
            }
        }
    })
    .await
    .map_err(|_| TransferError::Timeout(RESPONSE_TIMEOUT))??;

    if metadata.0 != incoming.filename
        || metadata.1 != incoming.size
        || metadata.2 != incoming.blake3
    {
        return Err(TransferError::UnexpectedMessage(
            "metadata không khớp request".into(),
        ));
    }

    let mut stream = tokio::time::timeout(RESPONSE_TIMEOUT, stream_rx.recv())
        .await
        .map_err(|_| TransferError::Timeout(RESPONSE_TIMEOUT))?
        .ok_or(TransferError::Closed)?;

    let mut file = open_target(&target)?;
    progress.begin(&incoming.filename, incoming.size);
    let mut hasher = blake3::Hasher::new();
    let mut written = 0u64;
    let mut buffer = vec![0u8; DATA_CHUNK];

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(TransferError::Cancelled);
        }
        match stream
            .read(&mut buffer)
            .await
            .map_err(|err| TransferError::Quinn(err.to_string()))?
        {
            Some(0) | None => break,
            Some(read) => {
                written += read as u64;
                if written > incoming.size {
                    return Err(TransferError::SizeMismatch {
                        expected: incoming.size,
                        actual: written,
                    });
                }
                hasher.update(&buffer[..read]);
                file.write_all(&buffer[..read])?;
                progress.add(read as u64);
            }
        }
    }

    if written != incoming.size {
        return Err(TransferError::SizeMismatch {
            expected: incoming.size,
            actual: written,
        });
    }
    file.flush()?;

    let actual = *hasher.finalize().as_bytes();
    if actual != incoming.blake3 {
        return Err(TransferError::DigestMismatch);
    }

    let peer_digest = tokio::time::timeout(COMPLETE_TIMEOUT, async {
        loop {
            match meta_rx.recv().await {
                Some(Msg::FileComplete { blake3, .. }) => return Ok(blake3),
                Some(_) => continue,
                None => return Err(TransferError::Closed),
            }
        }
    })
    .await
    .map_err(|_| TransferError::Timeout(COMPLETE_TIMEOUT))??;

    if peer_digest != actual {
        return Err(TransferError::DigestMismatch);
    }

    Ok(Completed {
        file_id,
        filename: incoming.filename,
        size: incoming.size,
        blake3: actual,
    })
}

/// Mở nơi ghi: đường dẫn (desktop) hoặc FD Android (SAF, đã detach).
fn open_target(target: &Target) -> Result<File, TransferError> {
    match target {
        Target::Path(path) => Ok(OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)?),
        Target::Fd(fd) => {
            // SAFETY: quyền sở hữu FD chuyển sang Rust; File drop = đóng FD đúng 1 lần.
            let file = unsafe { File::from_raw_fd(*fd) };
            // FD "rw" của SAF không tự truncate → cắt về 0, phần dư cũ sẽ làm lệch BLAKE3.
            let _ = file.set_len(0);
            Ok(file)
        }
    }
}

fn hash_reader(file: &mut File) -> Result<[u8; 32], std::io::Error> {
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; DATA_CHUNK];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(*hasher.finalize().as_bytes())
}

#[cfg(test)]
mod tests;
