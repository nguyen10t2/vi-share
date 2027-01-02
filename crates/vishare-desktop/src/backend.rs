use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    io,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use tokio::sync::mpsc as async_mpsc;
use vishare_core::{
    pairing::{ClientSession, HostSession, qr},
    protocol::RejectReason,
    transfer::{self, Decision, Receiver, Sender, Target, TransferProgress},
};

const PAIR_TIMEOUT: Duration = Duration::from_secs(120);
type SavedDestination = Arc<Mutex<Option<(PathBuf, bool)>>>;
type ActiveReceive = (
    u64,
    PathBuf,
    SavedDestination,
    Arc<AtomicBool>,
    Arc<Mutex<()>>,
);

#[derive(Debug)]
pub enum Command {
    ConfirmSas(bool),
    SendFile(PathBuf),
    SendChat(String),
    AcceptFile { file_id: u64, destination: PathBuf },
    RejectFile { file_id: u64 },
    Close,
}

pub enum Event {
    Invitation(String),
    Sas {
        code: String,
        peer_name: Option<String>,
    },
    Paired,
    Incoming {
        file_id: u64,
        filename: String,
        size: u64,
    },
    Accepted(u64, TransferProgress),
    RequestEnded(u64),
    SendStarted(TransferProgress),
    SendFailed(String),
    Sent,
    ChatSent(String),
    ChatReceived(String),
    ChatFailed(String),
    Received {
        file_id: u64,
        path: PathBuf,
        size: u64,
        duration: Duration,
    },
    Error(String),
    Closed,
}

pub struct Backend {
    commands: async_mpsc::UnboundedSender<Command>,
}

enum Start {
    Host(SocketAddr, String),
    Client(String, String),
}

enum Pairing {
    Host(HostSession),
    Client(ClientSession),
}

impl Backend {
    pub fn host(addr: SocketAddr, name: String) -> Result<(Self, mpsc::Receiver<Event>), String> {
        tracing::info!(role = "host", stage = "start", "backend lifecycle");
        if addr.ip().is_unspecified() {
            tracing::warn!(code = "invalid_host_address", "backend error");
            return Err("Địa chỉ host phải là IP cụ thể có thể truy cập".into());
        }
        Self::start(Start::Host(addr, name))
    }

    pub fn connect(payload: String, name: String) -> Result<(Self, mpsc::Receiver<Event>), String> {
        tracing::info!(role = "client", stage = "start", "backend lifecycle");
        qr::Invitation::decode(&payload, qr::unix_now()).map_err(|e| {
            tracing::warn!(code = "invalid_invitation", "backend error");
            e.to_string()
        })?;
        Self::start(Start::Client(payload, name))
    }

    fn start(start: Start) -> Result<(Self, mpsc::Receiver<Event>), String> {
        let (commands, command_rx) = async_mpsc::unbounded_channel();
        let (events, event_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("vishare-backend".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        tracing::error!(code = "runtime_create_failed", "backend error");
                        let _ = ready_tx.send(Err(error.to_string()));
                        return;
                    }
                };
                runtime.block_on(async move {
                    let host = match start {
                        Start::Host(addr, name) => match HostSession::create(addr, name) {
                            Ok(host) => Some(host),
                            Err(error) => {
                                tracing::error!(code = "host_create_failed", "backend error");
                                let _ = ready_tx.send(Err(error.to_string()));
                                return;
                            }
                        },
                        Start::Client(payload, name) => {
                            let _ = ready_tx.send(Ok(()));
                            run_client(payload, name, command_rx, events).await;
                            return;
                        }
                    };
                    let _ = ready_tx.send(Ok(()));
                    run_host(host.unwrap(), command_rx, events).await;
                });
            })
            .map_err(|e| {
                tracing::error!(code = "thread_spawn_failed", "backend error");
                e.to_string()
            })?;
        ready_rx.recv().map_err(|e| {
            tracing::error!(code = "startup_channel_closed", "backend error");
            e.to_string()
        })??;
        Ok((Self { commands }, event_rx))
    }

    pub fn command(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

async fn run_host(
    mut host: HostSession,
    mut commands: async_mpsc::UnboundedReceiver<Command>,
    events: mpsc::Sender<Event>,
) {
    tracing::info!(role = "host", stage = "waiting", "pairing lifecycle");
    let _ = events.send(Event::Invitation(host.invitation_payload()));
    let result = tokio::select! {
        result = host.accept(PAIR_TIMEOUT) => result.map_err(|e| e.to_string()),
        _ = wait_close(&mut commands, &events) => { host.close(); tracing::info!(stage = "closed", "backend lifecycle"); let _ = events.send(Event::Closed); return; }
    };
    match result {
        Ok(()) => run_pairing(Pairing::Host(host), 1, commands, events).await,
        Err(error) => finish_error(
            &events,
            format!("{error} (kiểm tra hai máy dùng cùng phiên bản ViShare)"),
            "connection_failed",
        ),
    }
}

async fn run_client(
    payload: String,
    name: String,
    mut commands: async_mpsc::UnboundedReceiver<Command>,
    events: mpsc::Sender<Event>,
) {
    tracing::info!(role = "client", stage = "connecting", "pairing lifecycle");
    let result = tokio::select! {
        result = ClientSession::connect_payload(&payload, name, PAIR_TIMEOUT) => result.map_err(|e| e.to_string()),
        _ = wait_close(&mut commands, &events) => { tracing::info!(stage = "closed", "backend lifecycle"); let _ = events.send(Event::Closed); return; }
    };
    match result {
        Ok(client) => run_pairing(Pairing::Client(client), 2, commands, events).await,
        Err(error) => finish_error(
            &events,
            format!("{error} (kiểm tra hai máy dùng cùng phiên bản ViShare)"),
            "connection_failed",
        ),
    }
}

async fn wait_close(
    commands: &mut async_mpsc::UnboundedReceiver<Command>,
    events: &mpsc::Sender<Event>,
) {
    loop {
        match commands.recv().await {
            None | Some(Command::Close) => return,
            Some(_) => {
                let _ = events.send(Event::Error("Phiên chưa sẵn sàng".into()));
            }
        }
    }
}

async fn run_pairing(
    mut pairing: Pairing,
    first_id: u64,
    mut commands: async_mpsc::UnboundedReceiver<Command>,
    events: mpsc::Sender<Event>,
) {
    let (code, peer_name) = match &pairing {
        Pairing::Host(p) => (p.sas(), p.peer_name()),
        Pairing::Client(p) => (p.sas(), p.peer_name()),
    };
    let Some(code) = code else {
        finish_error(&events, "Thiếu mã SAS".into(), "sas_missing");
        return;
    };
    tracing::info!(stage = "confirmation_requested", "pairing lifecycle");
    let _ = events.send(Event::Sas {
        code: code.to_owned(),
        peer_name: peer_name.map(str::to_owned),
    });
    loop {
        match commands.recv().await {
            Some(Command::ConfirmSas(true)) => {
                tracing::info!(decision = "confirmed", "pairing consent");
                break;
            }
            None | Some(Command::Close | Command::ConfirmSas(false)) => {
                tracing::info!(decision = "rejected_or_closed", "pairing consent");
                match &mut pairing {
                    Pairing::Host(p) => p.reject(),
                    Pairing::Client(p) => p.reject(),
                }
                tracing::info!(stage = "closed", "backend lifecycle");
                let _ = events.send(Event::Closed);
                return;
            }
            Some(_) => {
                let _ = events.send(Event::Error("Cần xác nhận SAS trước".into()));
            }
        }
    }
    let confirmed = tokio::select! {
        result = async { match &mut pairing { Pairing::Host(p) => p.confirm(PAIR_TIMEOUT).await, Pairing::Client(p) => p.confirm(PAIR_TIMEOUT).await } } => result.map_err(|e| e.to_string()),
        _ = wait_close(&mut commands, &events) => { tracing::info!(stage = "closed", "backend lifecycle"); let _ = events.send(Event::Closed); return; }
    };
    if let Err(error) = confirmed {
        finish_error(&events, error, "pairing_confirmation_failed");
        return;
    }
    let transfer = match pairing {
        Pairing::Host(p) => p.into_transfer(),
        Pairing::Client(p) => p.into_transfer(),
    };
    let (endpoint, connection, send, recv) = match transfer {
        Ok(transfer) => transfer,
        Err(error) => {
            finish_error(&events, error.to_string(), "transfer_setup_failed");
            return;
        }
    };
    let control = transfer::Control::spawn(send, recv, connection.clone());
    let sender = Sender::new(connection.clone(), Arc::clone(&control));
    let receiver = Receiver::start(connection.clone(), Arc::clone(&control), |_| Decision::Ask);
    tracing::info!(stage = "paired", "pairing lifecycle");
    let _ = events.send(Event::Paired);
    let mut next_id = first_id;
    let mut receiving: HashMap<u64, ActiveReceive> = HashMap::new();
    let (send_done, mut send_results) = async_mpsc::unbounded_channel();
    let (chat_send, mut chat_out) = async_mpsc::channel::<String>(32);
    let chat_control = Arc::clone(&control);
    let chat_events = events.clone();
    let chat_task = tokio::spawn(async move {
        while let Some(text) = chat_out.recv().await {
            match chat_control.send_chat(&text).await {
                Ok(()) => {
                    let _ = chat_events.send(Event::ChatSent(text));
                }
                Err(error) => {
                    let _ = chat_events.send(Event::ChatFailed(error.to_string()));
                }
            }
        }
    });
    let mut sending = false;
    let mut chat_open = true;
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                None | Some(Command::Close) => break,
                Some(Command::SendFile(path)) => {
                    if sending {
                        let _ = events.send(Event::Error("Đang gửi một file khác".into()));
                        continue;
                    }
                    tracing::info!(direction = "send", stage = "requested", "transfer lifecycle");
                    let id = next_id;
                    let Some(next) = next_id.checked_add(2) else { tracing::warn!(code = "transfer_id_exhausted", "backend error"); let _ = events.send(Event::Error("Hết mã file".into())); continue; };
                    next_id = next;
                    let progress = sender.progress();
                    progress.begin("", 0);
                    sending = true;
                    let _ = events.send(Event::SendStarted(progress));
                    let sender = sender.clone();
                    let send_done = send_done.clone();
                    tokio::spawn(async move {
                        let result = sender.send_file(id, path).await.map(|_| ()).map_err(|error| error.to_string());
                        let _ = send_done.send(result);
                    });
                }
                Some(Command::SendChat(text)) => {
                    if chat_send.try_send(text).is_err() {
                        let _ = events.send(Event::ChatFailed("Hàng đợi chat đã đầy hoặc phiên đã đóng".into()));
                    }
                }
                Some(Command::AcceptFile { file_id, destination }) => {
                    tracing::info!(decision = "accept", "transfer consent");
                    if receiving.contains_key(&file_id) {
                        let _ = events.send(Event::Error("File này đang được nhận".into()));
                        continue;
                    }
                    let Some(progress) = receiver.progress_for(file_id) else {
                        let _ = events.send(Event::Error("Yêu cầu nhận đã kết thúc".into()));
                        continue;
                    };
                    match create_receive_temporary(&destination) {
                        Ok((temporary, file)) => {
                            let saved = Arc::new(Mutex::new(None));
                            let saved_result = Arc::clone(&saved);
                            let temp_to_save = temporary.clone();
                            let shutdown = Arc::new(AtomicBool::new(false));
                            let shutdown_finalizer = Arc::clone(&shutdown);
                            let publication = Arc::new(Mutex::new(()));
                            let publication_finalizer = Arc::clone(&publication);
                            let target = Target::FinalizeCancellable(file.into(), Box::new(move |cancel| {
                                let _guard = publication_finalizer.lock().unwrap();
                                let path = save_received(&temp_to_save, &destination, &cancel, &shutdown_finalizer)?;
                                *saved_result.lock().unwrap() = Some(path);
                                Ok(())
                            }));
                            if let Err(error) = receiver.accept(file_id, target) {
                                tracing::warn!(code = "receive_accept_failed", "backend error");
                                if let Err(cleanup) = std::fs::remove_file(&temporary) {
                                    tracing::warn!(code = "temporary_cleanup_failed", "backend error");
                                    let _ = events.send(Event::Error(format!("Không thể xóa file tạm: {cleanup}")));
                                }
                                let _ = events.send(Event::Error(error.to_string()));
                            } else {
                                tracing::info!(direction = "receive", stage = "accepted", "transfer lifecycle");
                                receiving.insert(file_id, (file_id, temporary, saved, shutdown, publication));
                                let _ = events.send(Event::Accepted(file_id, progress));
                            }
                        }
                        Err(error) => { tracing::warn!(code = "temporary_create_failed", "backend error"); let _ = events.send(Event::Error(error.to_string())); }
                    }
                }
                Some(Command::RejectFile { file_id }) => {
                    tracing::info!(decision = "reject", "transfer consent");
                    if let Err(error) = receiver.reject(file_id, RejectReason::Declined) { tracing::warn!(code = "receive_reject_failed", "backend error"); let _ = events.send(Event::Error(error.to_string())); }
                }
                Some(Command::ConfirmSas(_)) => { let _ = events.send(Event::Error("SAS đã được xác nhận".into())); }
            },
            Some(result) = send_results.recv(), if sending => {
                sending = false;
                match result {
                    Ok(()) => { let _ = events.send(Event::Sent); }
                    Err(error) => { let _ = events.send(Event::SendFailed(error)); }
                }
            }
            request = receiver.next_request(Duration::from_secs(3600)) => {
                if let Some(file) = request { tracing::info!(direction = "receive", stage = "requested", "transfer lifecycle"); let _ = events.send(Event::Incoming { file_id: file.file_id, filename: file.filename, size: file.size }); }
            }
            message = control.next_chat(), if chat_open => match message {
                Some(text) => { let _ = events.send(Event::ChatReceived(text)); }
                None => chat_open = false,
            },
            result = receiver.next_with_id(Duration::from_secs(3600)) => match result {
                Some((_, Ok(completed))) => {
                    if let Some((_, temporary, saved, _, _)) = receiving.remove(&completed.file_id)
                        && let Some((destination, temporary_remains)) = saved.lock().unwrap().take()
                    {
                            if let Err(error) = cleanup_receive_temporary(&temporary, temporary_remains) {
                                tracing::warn!(code = "temporary_cleanup_failed", "backend error");
                                let _ = events.send(Event::Error(format!("Không thể xóa file tạm {}: {error}", temporary.display())));
                            }
                            tracing::info!(direction = "receive", stage = "completed", "transfer lifecycle");
                            let _ = events.send(Event::Received {
                                file_id: completed.file_id,
                                path: destination,
                                size: completed.size,
                                duration: completed.duration,
                            });
                    }
                }
                Some((file_id, Err(error))) => {
                    tracing::warn!(code = "receive_failed", "backend error");
                    let _ = events.send(Event::RequestEnded(file_id));
                    let _ = events.send(Event::Error(error.to_string()));
                    if let Some((_, temporary, saved, _, _)) = receiving.remove(&file_id) {
                        report_retained_receive(&events, &temporary, &saved);
                    }
                }
                None => {}
            },
            _ = connection.closed() => break,
        }
    }
    chat_task.abort();
    endpoint.close(0u32.into(), b"session closed");
    for (_, (_, temporary, saved, shutdown, publication)) in receiving {
        tracing::warn!(code = "receive_incomplete", "backend error");
        close_publication(&shutdown, publication, &events).await;
        report_retained_receive(&events, &temporary, &saved);
    }
    drop(receiver);
    drop(endpoint);
    tracing::info!(stage = "closed", "backend lifecycle");
    let _ = events.send(Event::Closed);
}

async fn close_publication(
    shutdown: &AtomicBool,
    publication: Arc<Mutex<()>>,
    events: &mpsc::Sender<Event>,
) {
    shutdown.store(true, Ordering::Relaxed);
    let mut barrier = tokio::task::spawn_blocking(move || drop(publication.lock().unwrap()));
    if tokio::time::timeout(Duration::from_secs(2), &mut barrier)
        .await
        .is_err()
    {
        let _ = events.send(Event::Error(
            "Đang chờ hệ thống file hoàn tất lưu file trước khi đóng".into(),
        ));
        let _ = barrier.await;
    }
}

fn report_retained_receive(
    events: &mpsc::Sender<Event>,
    temporary: &Path,
    saved: &SavedDestination,
) {
    let saved = saved.lock().unwrap();
    if let Some((path, _)) = saved.as_ref() {
        let _ = events.send(Event::Error(format!(
            "File đã lưu tại {}; xác nhận tới bên gửi có thể thất bại",
            path.display()
        )));
    }
    if saved
        .as_ref()
        .is_none_or(|(_, temporary_remains)| *temporary_remains)
    {
        let _ = events.send(Event::Error(format!(
            "File nhận được giữ tại {}",
            temporary.display()
        )));
    }
}

fn cleanup_receive_temporary(temporary: &Path, temporary_remains: bool) -> io::Result<()> {
    if temporary_remains {
        std::fs::remove_file(temporary)?;
    }
    Ok(())
}

fn create_receive_temporary(destination: &Path) -> io::Result<(PathBuf, File)> {
    if destination.file_name().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Đường dẫn đích không hợp lệ",
        ));
    }
    let directory = destination.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "Đường dẫn đích không hợp lệ")
    })?;
    const MAX_COLLISIONS: u32 = 10_000;
    for index in 0..=MAX_COLLISIONS {
        let path = directory.join(format!(".vishare-{}-{index}.part", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists && index < MAX_COLLISIONS => {}
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}

fn save_received(
    temporary: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    shutdown: &AtomicBool,
) -> io::Result<(PathBuf, bool)> {
    save_received_with(
        temporary,
        destination,
        cancel,
        shutdown,
        |source, target| std::fs::hard_link(source, target),
    )
}

fn save_received_with<F>(
    temporary: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    shutdown: &AtomicBool,
    link: F,
) -> io::Result<(PathBuf, bool)>
where
    F: Fn(&Path, &Path) -> io::Result<()>,
{
    const MAX_COLLISIONS: u32 = 10_000;
    let stem = destination.file_stem().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "Đường dẫn đích không hợp lệ")
    })?;
    for index in 0..=MAX_COLLISIONS {
        let candidate = if index == 0 {
            destination.to_path_buf()
        } else {
            let mut name = stem.to_os_string();
            name.push(format!(" ({index})"));
            if let Some(extension) = destination.extension() {
                name.push(".");
                name.push(extension);
            }
            destination.with_file_name(name)
        };
        if cancel.load(Ordering::Relaxed) || shutdown.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "transfer cancelled",
            ));
        }
        let result = match link(temporary, &candidate) {
            Ok(()) => return Ok((candidate, true)),
            #[cfg(target_os = "linux")]
            Err(error) if hard_link_unsupported(&error) => {
                if cancel.load(Ordering::Relaxed) || shutdown.load(Ordering::Relaxed) {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "transfer cancelled",
                    ));
                }
                rustix::fs::renameat_with(
                    rustix::fs::CWD,
                    temporary,
                    rustix::fs::CWD,
                    &candidate,
                    rustix::fs::RenameFlags::NOREPLACE,
                )
                .map(|()| (candidate, false))
                .map_err(io::Error::from)
            }
            Err(error) => Err(error),
        };
        match result {
            Ok(published) => return Ok(published),
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists && index < MAX_COLLISIONS => {}
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}

#[cfg(target_os = "linux")]
fn hard_link_unsupported(error: &io::Error) -> bool {
    use rustix::io::Errno;
    error.kind() == io::ErrorKind::Unsupported
        || matches!(
            error.raw_os_error().map(Errno::from_raw_os_error),
            Some(Errno::PERM | Errno::OPNOTSUPP | Errno::NOSYS | Errno::INVAL)
        )
}

fn finish_error(events: &mpsc::Sender<Event>, error: String, code: &'static str) {
    tracing::warn!(code, "backend error");
    tracing::info!(stage = "closed", "backend lifecycle");
    let _ = events.send(Event::Error(error));
    let _ = events.send(Event::Closed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    const TIMEOUT: Duration = Duration::from_secs(15);

    fn event(events: &mpsc::Receiver<Event>) -> Event {
        events
            .recv_timeout(TIMEOUT)
            .expect("backend event timed out")
    }

    #[test]
    fn receive_temporary_retries_collisions_and_ignores_destination_name_length() {
        let dir = std::env::temp_dir().join(format!(
            "vishare-temp-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let first = dir.join(format!(".vishare-{}-0.part", std::process::id()));
        std::fs::write(&first, b"retained partial").unwrap();
        #[cfg(unix)]
        {
            let link = dir.join(format!(".vishare-{}-1.part", std::process::id()));
            std::os::unix::fs::symlink("missing", link).unwrap();
        }
        let destination = dir.join("a".repeat(255));
        let (temporary, file) = create_receive_temporary(&destination).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
        }
        drop(file);
        assert_ne!(temporary, first);
        assert!(temporary.file_name().unwrap().len() < 64);
        assert_eq!(std::fs::read(&first).unwrap(), b"retained partial");
        #[cfg(unix)]
        assert_eq!(
            temporary,
            dir.join(format!(".vishare-{}-2.part", std::process::id()))
        );
        let (another, file) = create_receive_temporary(&destination).unwrap();
        drop(file);
        assert_ne!(temporary, another);
        assert!(create_receive_temporary(&dir.join("missing/file")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_received_skips_collisions_and_preserves_temporary_on_error() {
        let dir = std::env::temp_dir().join(format!(
            "vishare-save-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let temporary = dir.join("file.part");
        let destination = dir.join("file.txt");
        std::fs::write(&temporary, b"received").unwrap();
        std::fs::write(&destination, b"original").unwrap();
        std::fs::write(dir.join("file (1).txt"), b"other").unwrap();
        let actual = save_received(
            &temporary,
            &destination,
            &AtomicBool::new(false),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(actual, (dir.join("file (2).txt"), true));
        assert_eq!(std::fs::read(&destination).unwrap(), b"original");
        assert_eq!(std::fs::read(dir.join("file (1).txt")).unwrap(), b"other");
        assert_eq!(std::fs::read(&actual.0).unwrap(), b"received");
        #[cfg(unix)]
        {
            let link = dir.join("link.txt");
            std::os::unix::fs::symlink("absent", &link).unwrap();
            assert_eq!(
                save_received(
                    &temporary,
                    &link,
                    &AtomicBool::new(false),
                    &AtomicBool::new(false)
                )
                .unwrap(),
                (dir.join("link (1).txt"), true)
            );
            assert_eq!(std::fs::read_link(&link).unwrap(), PathBuf::from("absent"));
        }
        assert!(
            save_received(
                &temporary,
                &dir.join("missing/file.txt"),
                &AtomicBool::new(false),
                &AtomicBool::new(false)
            )
            .is_err()
        );
        assert_eq!(std::fs::read(&temporary).unwrap(), b"received");
        let missing_destination = dir.join("missing-source.txt");
        assert!(
            save_received(
                &dir.join("missing.part"),
                &missing_destination,
                &AtomicBool::new(false),
                &AtomicBool::new(false)
            )
            .is_err()
        );
        assert!(!missing_destination.exists());

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_waits_for_inflight_publication_and_blocks_new_ones() {
        let shutdown = Arc::new(AtomicBool::new(false));
        let gate = Arc::new(Mutex::new(()));
        let worker_gate = Arc::clone(&gate);
        let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let worker = tokio::task::spawn_blocking(move || {
            let _guard = worker_gate.lock().unwrap();
            let _ = entered_tx.send(());
            release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        });
        entered_rx.await.unwrap();
        let (events, _rx) = mpsc::channel();
        let shutdown_flag = Arc::clone(&shutdown);
        let task =
            tokio::spawn(async move { close_publication(&shutdown_flag, gate, &events).await });
        tokio::time::timeout(Duration::from_secs(1), async {
            while !shutdown.load(Ordering::Relaxed) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(!task.is_finished());
        release_tx.send(()).unwrap();
        worker.await.unwrap();
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        assert!(shutdown.load(Ordering::Relaxed));
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn unsupported_hard_links_leave_no_destination() {
        let dir = std::env::temp_dir().join(format!(
            "vishare-no-link-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let temporary = dir.join("verified.part");
        let destination = dir.join("destination");
        std::fs::write(&temporary, b"verified").unwrap();
        let result = save_received_with(
            &temporary,
            &destination,
            &AtomicBool::new(false),
            &AtomicBool::new(false),
            |_, _| Err(io::Error::from(io::ErrorKind::Unsupported)),
        );
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert!(!destination.exists());
        assert_eq!(std::fs::read(&temporary).unwrap(), b"verified");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rename_fallback_preserves_collisions_and_consumes_temporary() {
        let dir = std::env::temp_dir().join(format!(
            "vishare-rename-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let temporary = dir.join("verified.part");
        let destination = dir.join("file.txt");
        std::fs::write(&temporary, b"verified").unwrap();
        std::fs::write(&destination, b"original").unwrap();
        std::fs::write(dir.join("file (1).txt"), b"other").unwrap();
        let (published, temporary_remains) = save_received_with(
            &temporary,
            &destination,
            &AtomicBool::new(false),
            &AtomicBool::new(false),
            |_, _| Err(io::Error::from(io::ErrorKind::Unsupported)),
        )
        .unwrap();
        assert_eq!(published, dir.join("file (2).txt"));
        assert!(!temporary_remains);
        assert!(!temporary.exists());
        std::fs::write(&temporary, b"replacement").unwrap();
        cleanup_receive_temporary(&temporary, temporary_remains).unwrap();
        assert_eq!(std::fs::read(&temporary).unwrap(), b"replacement");
        assert_eq!(std::fs::read(&published).unwrap(), b"verified");
        assert_eq!(std::fs::read(&destination).unwrap(), b"original");
        assert_eq!(std::fs::read(dir.join("file (1).txt")).unwrap(), b"other");
        let (events, received) = mpsc::channel();
        report_retained_receive(
            &events,
            &temporary,
            &Arc::new(Mutex::new(Some((published, false)))),
        );
        assert!(
            matches!(received.try_recv().unwrap(), Event::Error(message) if message.contains("file (2).txt"))
        );
        assert!(received.try_recv().is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_ack_reports_both_published_and_temporary_paths() {
        let (events, received) = mpsc::channel();
        let saved = Arc::new(Mutex::new(Some((PathBuf::from("published"), true))));
        report_retained_receive(&events, Path::new("verified.part"), &saved);
        assert!(
            matches!(received.recv().unwrap(), Event::Error(message) if message.contains("published"))
        );
        assert!(
            matches!(received.recv().unwrap(), Event::Error(message) if message.contains("verified.part"))
        );
    }

    #[test]
    fn cancelled_save_does_not_publish() {
        let dir = std::env::temp_dir().join(format!(
            "vishare-cancel-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let temporary = dir.join("file.part");
        let destination = dir.join("file.txt");
        std::fs::write(&temporary, b"verified").unwrap();
        assert_eq!(
            save_received(
                &temporary,
                &destination,
                &AtomicBool::new(true),
                &AtomicBool::new(false)
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::Interrupted
        );
        assert!(!destination.exists());
        assert_eq!(std::fs::read(&temporary).unwrap(), b"verified");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn host_client_pair_and_transfer_files() {
        let dir = std::env::temp_dir().join(format!(
            "vishare-desktop-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let source = dir.join("source.txt");
        let destination = source.clone();
        let actual_destination = dir.join("source (1).txt");
        let content = b"desktop backend integration test\n";
        std::fs::write(&source, content).unwrap();

        let (host, host_events) =
            Backend::host("127.0.0.1:0".parse().unwrap(), "host".into()).unwrap();
        let Event::Invitation(payload) = event(&host_events) else {
            panic!("expected invitation")
        };
        let (client, client_events) = Backend::connect(payload, "client".into()).unwrap();
        let Event::Sas {
            code: host_code,
            peer_name: host_peer,
        } = event(&host_events)
        else {
            panic!("expected host SAS")
        };
        let Event::Sas {
            code: client_code,
            peer_name: client_peer,
        } = event(&client_events)
        else {
            panic!("expected client SAS")
        };
        assert_eq!(host_code, client_code);
        assert_eq!(host_peer.as_deref(), Some("client"));
        assert_eq!(client_peer.as_deref(), Some("host"));
        host.command(Command::ConfirmSas(true));
        client.command(Command::ConfirmSas(true));
        assert!(matches!(event(&host_events), Event::Paired));
        assert!(matches!(event(&client_events), Event::Paired));

        host.command(Command::SendChat("Xin chào".into()));
        assert!(matches!(event(&host_events), Event::ChatSent(text) if text == "Xin chào"));
        assert!(matches!(event(&client_events), Event::ChatReceived(text) if text == "Xin chào"));
        client.command(Command::SendChat("Hello".into()));
        assert!(matches!(event(&client_events), Event::ChatSent(text) if text == "Hello"));
        assert!(matches!(event(&host_events), Event::ChatReceived(text) if text == "Hello"));
        host.command(Command::SendChat(" ".into()));
        assert!(matches!(event(&host_events), Event::ChatFailed(_)));

        host.command(Command::SendFile(source.clone()));
        let Event::SendStarted(send_progress) = event(&host_events) else {
            panic!("expected send progress")
        };
        host.command(Command::SendFile(source.clone()));
        assert!(
            matches!(event(&host_events), Event::Error(error) if error == "Đang gửi một file khác")
        );
        let Event::Incoming {
            file_id,
            filename,
            size,
        } = event(&client_events)
        else {
            panic!("expected incoming file")
        };
        assert_eq!(filename, "source.txt");
        assert_eq!(size, content.len() as u64);
        client.command(Command::AcceptFile {
            file_id,
            destination: destination.clone(),
        });
        let Event::Accepted(id, receive_progress) = event(&client_events) else {
            panic!("expected receive progress")
        };
        assert_eq!(id, file_id);
        assert!(
            matches!(event(&client_events), Event::Received { path, .. } if path == actual_destination)
        );
        assert!(matches!(event(&host_events), Event::Sent));
        assert_eq!(
            send_progress.snapshot(),
            (
                "source.txt".into(),
                content.len() as u64,
                content.len() as u64
            )
        );
        assert_eq!(
            receive_progress.snapshot(),
            (
                "source.txt".into(),
                content.len() as u64,
                content.len() as u64
            )
        );
        assert_eq!(std::fs::read(&destination).unwrap(), content);
        assert_eq!(std::fs::read(&actual_destination).unwrap(), content);

        client.command(Command::SendFile(source));
        assert!(matches!(event(&client_events), Event::SendStarted(_)));
        let Event::Incoming { file_id, .. } = event(&host_events) else {
            panic!("expected incoming file to reject")
        };
        host.command(Command::RejectFile { file_id });
        let expected =
            vishare_core::transfer::TransferError::Rejected(RejectReason::Declined).to_string();
        assert!(matches!(event(&client_events), Event::SendFailed(error) if error == expected));
        assert!(matches!(event(&host_events), Event::RequestEnded(id) if id == file_id));
        assert!(matches!(event(&host_events), Event::Error(error) if error == expected));
        host.command(Command::Close);
        assert!(matches!(event(&host_events), Event::Closed));
        client.command(Command::Close);
        assert!(matches!(event(&client_events), Event::Closed));
    }

    #[test]
    fn receives_multiple_files_without_crossing_progress_or_cleanup() {
        use vishare_core::protocol::{self, Msg};

        let dir = std::env::temp_dir().join(format!(
            "vishare-desktop-multi-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let (host, events) = Backend::host("127.0.0.1:0".parse().unwrap(), "host".into()).unwrap();
        let Event::Invitation(payload) = event(&events) else {
            panic!("expected invitation")
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let mut client = runtime.block_on(async {
            ClientSession::connect_payload(&payload, "client", TIMEOUT)
                .await
                .unwrap()
        });
        assert!(matches!(event(&events), Event::Sas { .. }));
        host.command(Command::ConfirmSas(true));
        runtime.block_on(client.confirm(TIMEOUT)).unwrap();
        assert!(matches!(event(&events), Event::Paired));
        let (_endpoint, connection, mut send, mut recv) = client.into_transfer().unwrap();
        let mut progresses = Vec::new();
        for (id, size) in [(2, 6), (4, 5)] {
            runtime.block_on(async {
                protocol::write_message(
                    &mut send,
                    &Msg::TransferRequest {
                        file_id: id,
                        filename: format!("{id}.txt"),
                        size,
                    },
                )
                .await
                .unwrap();
            });
            assert!(matches!(event(&events), Event::Incoming { file_id, .. } if file_id == id));
            host.command(Command::AcceptFile {
                file_id: id,
                destination: dir.join(format!("{id}.txt")),
            });
            let Event::Accepted(file_id, progress) = event(&events) else {
                panic!("expected accepted")
            };
            assert_eq!(file_id, id);
            progresses.push(progress);
            runtime.block_on(async {
                loop {
                    match protocol::read_message(&mut recv).await.unwrap() {
                        Msg::TransferQueued { .. } => continue,
                        Msg::TransferAccept { file_id } if file_id == id => break,
                        other => panic!("unexpected response: {other:?}"),
                    }
                }
                protocol::write_message(
                    &mut send,
                    &Msg::FileMetadata {
                        file_id: id,
                        filename: format!("{id}.txt"),
                        size,
                    },
                )
                .await
                .unwrap();
            });
        }
        let (first, mut second) = runtime.block_on(async {
            let mut first = connection.open_uni().await.unwrap();
            first.write_all(&2u64.to_le_bytes()).await.unwrap();
            first.write_all(b"abc").await.unwrap();
            let mut second = connection.open_uni().await.unwrap();
            second.write_all(&4u64.to_le_bytes()).await.unwrap();
            second.write_all(b"hello").await.unwrap();
            tokio::time::timeout(TIMEOUT, async {
                while progresses[0].snapshot().1 != 3 || progresses[1].snapshot().1 != 5 {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            (first, second)
        });
        assert_eq!(progresses[0].snapshot(), ("2.txt".into(), 3, 6));
        assert_eq!(progresses[1].snapshot(), ("4.txt".into(), 5, 5));
        runtime
            .block_on(protocol::write_message(
                &mut send,
                &Msg::TransferCancel { file_id: 2 },
            ))
            .unwrap();
        assert!(matches!(event(&events), Event::RequestEnded(2)));
        assert!(matches!(event(&events), Event::Error(_)));
        assert!(matches!(event(&events), Event::Error(_)));
        drop(first);
        runtime.block_on(async {
            second.finish().unwrap();
            protocol::write_message(
                &mut send,
                &Msg::FileComplete {
                    file_id: 4,
                    blake3: [
                        0xea, 0x8f, 0x16, 0x3d, 0xb3, 0x86, 0x82, 0x92, 0x5e, 0x44, 0x91, 0xc5,
                        0xe5, 0x8d, 0x4b, 0xb3, 0x50, 0x6e, 0xf8, 0xc1, 0x4e, 0xb7, 0x8a, 0x86,
                        0xe9, 0x08, 0xc5, 0x62, 0x4a, 0x67, 0x20, 0x0f,
                    ],
                },
            )
            .await
            .unwrap();
        });
        assert!(
            matches!(event(&events), Event::Received { path, .. } if path == dir.join("4.txt"))
        );
        assert_eq!(std::fs::read(dir.join("4.txt")).unwrap(), b"hello");
        host.command(Command::Close);
        assert!(matches!(event(&events), Event::Closed));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
