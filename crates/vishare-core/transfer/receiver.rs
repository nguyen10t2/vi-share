use super::*;

/// Câu trả lời của người dùng cho một transfer đang chờ.
enum Answer {
    Accept(Target),
    Reject(RejectReason),
}

/// Chờ người dùng bấm Accept tối đa 120s (`docs/pairing-protocol.md`: timeout SAS 120s).
const ANSWER_TIMEOUT: Duration = Duration::from_secs(120);

pub struct Receiver {
    outcomes: Mutex<mpsc::Receiver<(u64, Result<Completed, TransferError>)>>,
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
                    } = msg
                    else {
                        continue;
                    };
                    let incoming = IncomingFile {
                        file_id,
                        filename,
                        size,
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
                        let file_id = incoming.file_id;
                        let result =
                            resolve(control, streams, incoming, answer_rx, answers, progress).await;
                        let _ = out.send((file_id, result)).await;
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
        let mut requests = self.requests.try_lock().ok()?;
        while let Ok(request) = requests.try_recv() {
            if self.answers.lock().unwrap().contains_key(&request.file_id) {
                return Some(request);
            }
        }
        None
    }

    /// Không chặn: lấy 1 kết quả transfer nếu có — cho UI poll qua `snapshot()`.
    pub fn try_next_result(&self) -> Option<Result<Completed, TransferError>> {
        self.outcomes
            .try_lock()
            .ok()?
            .try_recv()
            .ok()
            .map(|(_, result)| result)
    }

    /// Chỉ dành cho luồng hỏi người dùng: chờ tối đa `timeout` một `TransferRequest`.
    pub async fn next_request(&self, timeout: Duration) -> Option<IncomingFile> {
        tokio::time::timeout(timeout, async {
            let mut requests = self.requests.lock().await;
            while let Some(request) = requests.recv().await {
                if self.answers.lock().unwrap().contains_key(&request.file_id) {
                    return Some(request);
                }
            }
            None
        })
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
        sender
            .send(Answer::Accept(target))
            .map_err(|_| TransferError::Closed)
    }

    pub fn reject(&self, file_id: u64, reason: RejectReason) -> Result<(), TransferError> {
        let sender = self
            .answers
            .lock()
            .unwrap()
            .remove(&file_id)
            .ok_or(TransferError::Closed)?;
        sender
            .send(Answer::Reject(reason))
            .map_err(|_| TransferError::Closed)
    }

    /// Kết quả đã hoàn tất của một transfer (ok hoặc lỗi) — chờ tối đa `timeout`.
    pub async fn next(&self, timeout: Duration) -> Option<Result<Completed, TransferError>> {
        self.next_with_id(timeout).await.map(|(_, result)| result)
    }

    /// Like `next`, but also identifies transfers that fail.
    pub async fn next_with_id(
        &self,
        timeout: Duration,
    ) -> Option<(u64, Result<Completed, TransferError>)> {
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

    let result = async {
        control.send(&Msg::TransferAccept { file_id }).await?;

        receive_one(
            Arc::clone(&control),
            incoming,
            meta_rx,
            stream_rx,
            cancel,
            target,
            progress,
        )
        .await
    }
    .await;
    if result.is_err() {
        let _ = control.send(&Msg::TransferCancel { file_id }).await;
    }
    streams.lock().unwrap().remove(&file_id);
    control.unregister(file_id);
    result
}

async fn receive_one(
    control: Arc<Control>,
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
                }) if id == file_id => return Ok((filename, size)),
                Some(_) => continue,
                None => return Err(TransferError::Closed),
            }
        }
    })
    .await
    .map_err(|_| TransferError::Timeout(RESPONSE_TIMEOUT))??;

    if metadata.0 != incoming.filename || metadata.1 != incoming.size {
        return Err(TransferError::UnexpectedMessage(
            "metadata không khớp request".into(),
        ));
    }

    let mut stream = tokio::time::timeout(RESPONSE_TIMEOUT, stream_rx.recv())
        .await
        .map_err(|_| TransferError::Timeout(RESPONSE_TIMEOUT))?
        .ok_or(TransferError::Closed)?;

    type Finalizer = Box<dyn FnOnce() -> std::io::Result<()> + Send>;
    let (target, finalize): (Target, Option<Finalizer>) = match target {
        Target::Finalize(fd, finalize) => (Target::Fd(fd), Some(finalize)),
        Target::FinalizeCancellable(fd, finalize) => {
            let cancel = Arc::clone(&cancel);
            (Target::Fd(fd), Some(Box::new(move || finalize(cancel))))
        }
        other => (other, None),
    };
    let mut file = tokio::fs::File::from_std(open_target(target)?);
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
                file.write_all(&buffer[..read]).await?;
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
    file.flush().await?;

    let actual = *hasher.finalize().as_bytes();

    // Đối chiếu digest với bên gửi qua `FileComplete` (bên gửi hash trong lúc gửi).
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
    drop(file);
    if cancel.load(Ordering::Relaxed) {
        return Err(TransferError::Cancelled);
    }
    if let Some(finalize) = finalize {
        tokio::task::spawn_blocking(finalize)
            .await
            .map_err(|err| TransferError::Quinn(err.to_string()))??;
    }
    control.send(&Msg::TransferDone { file_id }).await?;

    Ok(Completed {
        file_id,
        filename: incoming.filename,
        size: incoming.size,
        blake3: actual,
    })
}

/// Mở nơi ghi: đường dẫn (desktop) hoặc FD Android (SAF, đã detach).
fn open_target(target: Target) -> Result<File, TransferError> {
    match target {
        Target::Path(path) => Ok(OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)?),
        Target::Finalize(..) | Target::FinalizeCancellable(..) => unreachable!(),
        Target::Fd(fd) => {
            let file = File::from(fd);
            // FD "rw" của SAF không tự truncate → cắt về 0, phần dư cũ sẽ làm lệch BLAKE3.
            file.set_len(0)?;
            Ok(file)
        }
    }
}
