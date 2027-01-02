use std::{
    collections::VecDeque,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    time::{Duration, Instant},
};

use vishare_core::transfer::TransferProgress;

use crate::backend::{Command, Event};

const CHAT_HISTORY_LIMIT: usize = 200;
const RECEIVED_HISTORY_LIMIT: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Connection,
    Transfer,
    Chat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Success,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    pub message: String,
}

impl Notice {
    fn info(message: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Info,
            message: message.into(),
        }
    }

    fn success(message: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Success,
            message: message.into(),
        }
    }

    fn error(message: impl Into<String>) -> Self {
        Self {
            kind: NoticeKind::Error,
            message: message.into(),
        }
    }
}

impl Default for Notice {
    fn default() -> Self {
        Self::info("Tạo lời mời hoặc nhập mã mời để kết nối")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SessionPhase {
    #[default]
    Disconnected,
    StartingHost,
    Hosting {
        invitation: String,
    },
    Connecting,
    Verifying {
        code: String,
        peer_name: Option<String>,
    },
    Confirming,
    Paired,
    Closing,
}

impl SessionPhase {
    pub fn verification(&self) -> Option<(&str, Option<&str>)> {
        match self {
            Self::Verifying { code, peer_name } => Some((code, peer_name.as_deref())),
            _ => None,
        }
    }

    pub fn paired(&self) -> bool {
        matches!(self, Self::Paired)
    }

    pub fn has_backend(&self) -> bool {
        !matches!(self, Self::Disconnected)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingFile {
    pub id: u64,
    pub filename: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMessage {
    pub outgoing: bool,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceivedFile {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub duration: Duration,
}

pub struct ActiveProgress {
    source: TransferProgress,
    previous: Option<(u64, Instant)>,
    pub filename: String,
    pub bytes: u64,
    pub total: u64,
    pub speed: u64,
    pub active: bool,
}

impl ActiveProgress {
    fn new(source: TransferProgress) -> Self {
        Self {
            source,
            previous: None,
            filename: String::new(),
            bytes: 0,
            total: 0,
            speed: 0,
            active: false,
        }
    }

    fn sample(&mut self, now: Instant) -> bool {
        let (filename, bytes, total) = self.source.snapshot();
        let active = self.source.is_active();
        if filename.is_empty() {
            return false;
        }
        if self.filename != filename {
            self.previous = None;
        }
        let speed = self
            .previous
            .and_then(|(last, at)| {
                let elapsed = now.checked_duration_since(at)?.as_nanos();
                if elapsed == 0 || bytes < last {
                    return None;
                }
                Some(
                    ((bytes - last) as u128 * 1_000_000_000 / elapsed).min(u64::MAX as u128) as u64,
                )
            })
            .unwrap_or(0);
        self.previous = Some((bytes, now));
        let changed = self.filename != filename
            || self.bytes != bytes
            || self.total != total
            || self.speed != speed
            || self.active != active;
        self.filename = filename;
        self.bytes = bytes;
        self.total = total;
        self.speed = speed;
        self.active = active;
        changed
    }

    pub fn fraction(&self) -> Option<f32> {
        (self.total > 0).then(|| (self.bytes.min(self.total) as f64 / self.total as f64) as f32)
    }

    pub fn label(&self) -> String {
        if self.filename.is_empty() {
            return "Đang chuẩn bị…".into();
        }
        let sent = format_bytes(self.bytes);
        let speed = format_bytes(self.speed);
        if self.total == 0 {
            return format!(
                "{} · {sent} · Không rõ tổng kích thước · {speed}/s",
                self.filename
            );
        }
        let percent = ((self.bytes as u128 * 100 / self.total as u128).min(100)) as u64;
        format!(
            "{} · {sent} / {} · {percent}% · {speed}/s",
            self.filename,
            format_bytes(self.total)
        )
    }
}

pub enum Action {
    Navigate(Page),
    HostLan(String),
    HostLocal,
    HostCli(SocketAddr),
    Connect(String),
    ConfirmSas(bool),
    Close,
    SendFile(PathBuf),
    AcceptFile {
        id: u64,
        filename: String,
    },
    ReceivePrepared {
        id: u64,
        destination: Result<PathBuf, String>,
    },
    RejectFile(u64),
    SendChat(String),
    FilePickerFailed(String),
    StartFailed(String),
    OpenReceivedFolder(PathBuf),
}

pub enum Effect {
    StartHost(SocketAddr),
    Connect(String),
    Backend(Command),
    PrepareReceive { id: u64, filename: String },
    OpenFolder(PathBuf),
}

#[derive(Default)]
pub struct ViewModel {
    pub page: Page,
    pub session: SessionPhase,
    pub incoming: Vec<IncomingFile>,
    pub sending: Option<ActiveProgress>,
    pub receiving: Vec<(u64, ActiveProgress)>,
    pub received: Vec<ReceivedFile>,
    pub chat: VecDeque<ChatMessage>,
    pub chat_unread: bool,
    pub chat_sending: bool,
    pub notice: Notice,
}

impl ViewModel {
    pub fn new() -> Self {
        Self {
            notice: Notice::info("Tạo lời mời hoặc nhập mã mời để kết nối"),
            ..Self::default()
        }
    }

    pub fn dispatch(&mut self, action: Action) -> Vec<Effect> {
        match action {
            Action::Navigate(page) => {
                self.page = page;
                if page == Page::Chat {
                    self.chat_unread = false;
                }
                Vec::new()
            }
            Action::HostLan(text) => match lan_address(&text) {
                Ok(address) => self.start_host(address),
                Err(error) => {
                    self.notice = Notice::error(error);
                    Vec::new()
                }
            },
            Action::HostLocal => self.start_host(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))),
            Action::HostCli(address) => match validate_cli_address(address) {
                Ok(address) => self.start_host(address),
                Err(error) => {
                    self.notice = Notice::error(error);
                    Vec::new()
                }
            },
            Action::Connect(payload) => {
                let payload = payload.trim();
                if payload.is_empty() {
                    self.notice = Notice::error("Vui lòng nhập hoặc dán mã mời");
                    return Vec::new();
                }
                self.session = SessionPhase::Connecting;
                self.received.clear();
                self.notice = Notice::info("Đang kết nối…");
                vec![Effect::Connect(payload.to_owned())]
            }
            Action::ConfirmSas(confirmed) => {
                if !matches!(self.session, SessionPhase::Verifying { .. }) {
                    return Vec::new();
                }
                self.session = if confirmed {
                    self.notice = Notice::info("Đang chờ xác nhận từ thiết bị kia…");
                    SessionPhase::Confirming
                } else {
                    self.notice = Notice::info("Đã từ chối kết nối");
                    SessionPhase::Closing
                };
                vec![Effect::Backend(Command::ConfirmSas(confirmed))]
            }
            Action::Close => {
                if self.session.has_backend() {
                    self.session = SessionPhase::Closing;
                    vec![Effect::Backend(Command::Close)]
                } else {
                    Vec::new()
                }
            }
            Action::SendFile(path) => {
                if !self.session.paired() {
                    return Vec::new();
                }
                if self.sending.is_some() {
                    self.notice = Notice::error("Đang gửi một file khác");
                    return Vec::new();
                }
                vec![Effect::Backend(Command::SendFile(path))]
            }
            Action::AcceptFile { id, filename } => {
                if !vishare_core::protocol::is_safe_filename(&filename) {
                    self.notice = Notice::error("Tên file không hợp lệ");
                    return Vec::new();
                }
                vec![Effect::PrepareReceive { id, filename }]
            }
            Action::ReceivePrepared { id, destination } => match destination {
                Ok(destination) => {
                    self.notice = Notice::info("Đang gửi yêu cầu nhận…");
                    vec![Effect::Backend(Command::AcceptFile {
                        file_id: id,
                        destination,
                    })]
                }
                Err(error) => {
                    self.notice = Notice::error(format!("Không thể chuẩn bị nơi lưu: {error}"));
                    Vec::new()
                }
            },
            Action::RejectFile(id) => {
                self.incoming.retain(|file| file.id != id);
                vec![Effect::Backend(Command::RejectFile { file_id: id })]
            }
            Action::SendChat(text) => {
                if text.trim().is_empty() || text.len() > vishare_core::transfer::MAX_CHAT_BYTES {
                    self.notice = Notice::error("Tin nhắn rỗng hoặc quá dài");
                    return Vec::new();
                }
                if self.chat_sending || !self.session.paired() {
                    return Vec::new();
                }
                self.chat_sending = true;
                vec![Effect::Backend(Command::SendChat(text))]
            }
            Action::FilePickerFailed(error) => {
                self.notice = Notice::error(format!("Lỗi chọn file: {error}"));
                Vec::new()
            }
            Action::StartFailed(error) => {
                self.start_failed(error);
                Vec::new()
            }
            Action::OpenReceivedFolder(path) => vec![Effect::OpenFolder(path)],
        }
    }

    pub fn start_failed(&mut self, error: String) {
        self.session = SessionPhase::Disconnected;
        self.notice = Notice::error(format!("Lỗi: {error}"));
    }

    pub fn open_folder_failed(&mut self, error: String) {
        self.notice = Notice::error(format!("Không thể mở thư mục: {error}"));
    }

    pub fn backend_event(&mut self, event: Event) {
        match event {
            Event::Invitation(invitation) => {
                self.session = SessionPhase::Hosting { invitation };
                self.notice = Notice::info("Sao chép lời mời và gửi cho thiết bị kia");
            }
            Event::Sas { code, peer_name } => {
                self.session = SessionPhase::Verifying { code, peer_name };
                self.notice = Notice::info("So sánh mã trên cả hai thiết bị");
            }
            Event::Paired => {
                self.session = SessionPhase::Paired;
                self.page = Page::Transfer;
                self.notice = Notice::success("Đã kết nối");
            }
            Event::Incoming {
                file_id,
                filename,
                size,
            } => self.incoming.push(IncomingFile {
                id: file_id,
                filename,
                size,
            }),
            Event::Accepted(file_id, progress) => {
                self.incoming.retain(|file| file.id != file_id);
                self.receiving
                    .push((file_id, ActiveProgress::new(progress)));
            }
            Event::RequestEnded(file_id) => {
                self.incoming.retain(|file| file.id != file_id);
                self.receiving.retain(|(id, _)| *id != file_id);
            }
            Event::SendStarted(progress) => {
                self.sending = Some(ActiveProgress::new(progress));
            }
            Event::SendFailed(error) => {
                self.sending = None;
                self.notice = Notice::error(format!("Lỗi: {error}"));
            }
            Event::Sent => {
                self.sending = None;
                self.notice = Notice::success("Đã gửi file");
            }
            Event::ChatSent(text) => {
                self.chat_sending = false;
                self.push_chat(true, text);
                self.notice = Notice::info("Đã gửi; chưa có xác nhận nhận tin");
            }
            Event::ChatReceived(text) => {
                self.chat_unread |= self.page != Page::Chat;
                self.push_chat(false, text);
            }
            Event::ChatFailed(error) => {
                self.chat_sending = false;
                self.notice = Notice::error(format!("Lỗi chat: {error}"));
            }
            Event::Received {
                file_id,
                path,
                size,
                duration,
            } => {
                let progress = self
                    .receiving
                    .iter()
                    .position(|(id, _)| *id == file_id)
                    .map(|index| self.receiving.remove(index).1);
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_owned)
                    .or_else(|| {
                        progress
                            .as_ref()
                            .filter(|progress| !progress.filename.is_empty())
                            .map(|progress| progress.filename.clone())
                    })
                    .unwrap_or_else(|| path.display().to_string());
                if self.received.len() == RECEIVED_HISTORY_LIMIT {
                    self.received.remove(0);
                }
                self.received.push(ReceivedFile {
                    path: path.clone(),
                    name,
                    size,
                    duration,
                });
                self.notice = Notice::success(format!("Đã nhận file: {}", path.display()));
            }
            Event::Error(error) => self.notice = Notice::error(format!("Lỗi: {error}")),
            Event::Closed => {
                self.session = SessionPhase::Disconnected;
                self.incoming.clear();
                self.sending = None;
                self.receiving.clear();
                self.received.clear();
                self.chat.clear();
                self.chat_unread = false;
                self.chat_sending = false;
                if self.notice.kind != NoticeKind::Error {
                    self.notice = Notice::info("Đã đóng kết nối");
                }
            }
        }
    }

    pub fn sample_progress(&mut self, now: Instant) -> bool {
        let mut changed = self.sending.as_mut().is_some_and(|p| p.sample(now));
        for (_, progress) in &mut self.receiving {
            changed |= progress.sample(now);
        }
        changed
    }

    pub fn has_progress(&self) -> bool {
        self.sending.is_some() || !self.receiving.is_empty()
    }

    pub fn remove_received_paths(&mut self, missing: &[PathBuf]) -> bool {
        if missing.is_empty() {
            return false;
        }
        let before = self.received.len();
        self.received
            .retain(|file| !missing.iter().any(|path| path == &file.path));
        self.received.len() != before
    }

    fn start_host(&mut self, address: SocketAddr) -> Vec<Effect> {
        self.session = SessionPhase::StartingHost;
        self.received.clear();
        self.notice = Notice::info("Đang tạo lời mời…");
        vec![Effect::StartHost(address)]
    }

    fn push_chat(&mut self, outgoing: bool, text: String) {
        if self.chat.len() == CHAT_HISTORY_LIMIT {
            self.chat.pop_front();
        }
        self.chat.push_back(ChatMessage { outgoing, text });
    }
}

fn lan_address(text: &str) -> Result<SocketAddr, String> {
    let ip: Ipv4Addr = text
        .trim()
        .parse()
        .map_err(|_| "Nhập địa chỉ IPv4 LAN hợp lệ của máy này".to_string())?;
    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() || ip.is_broadcast() {
        return Err("Chọn IPv4 LAN cụ thể, không dùng loopback hoặc địa chỉ quảng bá".into());
    }
    Ok(SocketAddr::from((ip, 0)))
}

fn validate_cli_address(addr: SocketAddr) -> Result<SocketAddr, String> {
    if addr.ip().is_unspecified()
        || addr.ip().is_multicast()
        || addr.ip() == IpAddr::V4(Ipv4Addr::BROADCAST)
    {
        return Err(
            "Địa chỉ host phải là IP cụ thể, không dùng địa chỉ wildcard hoặc multicast".into(),
        );
    }
    Ok(addr)
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;
    if bytes < KB {
        return format!("{bytes} bytes");
    }
    let (value, unit) = if bytes < MB {
        (bytes as f64 / KB as f64, "KB")
    } else if bytes < GB {
        (bytes as f64 / MB as f64, "MB")
    } else {
        (bytes as f64 / GB as f64, "GB")
    };
    format!("{} {unit}", trim_decimal(format!("{value:.3}")))
}

pub(crate) fn format_duration(duration: Duration) -> String {
    if duration.as_secs() < 1 {
        return format!("{} ms", duration.as_millis());
    }
    if duration.as_secs() < 60 {
        return format!(
            "{} giây",
            trim_decimal(format!("{:.2}", duration.as_secs_f64()))
        );
    }
    let seconds = duration.as_secs();
    format!("{} phút {} giây", seconds / 60, seconds % 60)
}

fn trim_decimal(mut value: String) -> String {
    if value.contains('.') {
        while value.ends_with('0') {
            value.pop();
        }
        if value.ends_with('.') {
            value.pop();
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_inputs_validate_before_starting_a_backend() {
        let mut vm = ViewModel::new();
        assert!(matches!(
            vm.dispatch(Action::HostLan("192.168.1.10".into())).as_slice(),
            [Effect::StartHost(address)] if address == &"192.168.1.10:0".parse().unwrap()
        ));
        assert_eq!(vm.session, SessionPhase::StartingHost);

        let mut vm = ViewModel::new();
        assert!(vm.dispatch(Action::HostLan("127.0.0.1".into())).is_empty());
        assert_eq!(vm.notice.kind, NoticeKind::Error);
        assert!(vm.dispatch(Action::Connect("  ".into())).is_empty());
        assert_eq!(vm.notice.message, "Vui lòng nhập hoặc dán mã mời");
    }

    #[test]
    fn start_errors_arrive_as_view_model_actions() {
        let mut vm = ViewModel::new();
        vm.dispatch(Action::StartFailed("bad address".into()));
        assert_eq!(vm.session, SessionPhase::Disconnected);
        assert_eq!(vm.notice.kind, NoticeKind::Error);
        assert!(vm.notice.message.contains("bad address"));
    }

    #[test]
    fn session_events_move_through_verification_and_into_transfer() {
        let mut vm = ViewModel::new();
        vm.backend_event(Event::Sas {
            code: "1234 5678".into(),
            peer_name: Some("peer".into()),
        });
        assert!(matches!(vm.session, SessionPhase::Verifying { .. }));
        assert!(matches!(
            vm.dispatch(Action::ConfirmSas(true)).as_slice(),
            [Effect::Backend(Command::ConfirmSas(true))]
        ));

        vm.backend_event(Event::Paired);
        assert!(vm.session.paired());
        assert_eq!(vm.page, Page::Transfer);
    }

    #[test]
    fn unsafe_receive_names_are_rejected_before_filesystem_effects() {
        let mut vm = ViewModel::new();
        assert!(
            vm.dispatch(Action::AcceptFile {
                id: 1,
                filename: "../outside".into(),
            })
            .is_empty()
        );
        assert_eq!(vm.notice.kind, NoticeKind::Error);
    }

    #[test]
    fn incoming_chat_marks_tab_unread_until_chat_is_opened() {
        let mut vm = ViewModel::new();
        vm.backend_event(Event::ChatReceived("giữ  khoảng\ttrắng ".into()));
        assert_eq!(vm.chat.back().unwrap().text, "giữ  khoảng\ttrắng ");
        vm.backend_event(Event::ChatReceived("Xin chào".into()));
        assert!(vm.chat_unread);

        vm.dispatch(Action::Navigate(Page::Chat));
        assert!(!vm.chat_unread);
        vm.backend_event(Event::ChatReceived("Đang xem chat".into()));
        assert!(!vm.chat_unread);

        vm.dispatch(Action::Navigate(Page::Transfer));
        vm.backend_event(Event::ChatReceived("Tin mới".into()));
        assert!(vm.chat_unread);
    }

    #[test]
    fn multiple_receive_progresses_and_chat_history_remain_independent() {
        let mut vm = ViewModel::new();
        for id in 1..=2 {
            let progress = TransferProgress::default();
            progress.begin(&format!("{id}.txt"), 10);
            vm.backend_event(Event::Accepted(id, progress));
        }
        assert_eq!(vm.receiving.len(), 2);

        for index in 0..CHAT_HISTORY_LIMIT + 5 {
            vm.backend_event(Event::ChatReceived(index.to_string()));
        }
        assert_eq!(vm.chat.len(), CHAT_HISTORY_LIMIT);
        assert_eq!(
            vm.chat.front().map(|message| message.text.as_str()),
            Some("5")
        );
    }

    #[test]
    fn cli_host_validation_allows_loopback_but_rejects_wildcard_and_multicast() {
        assert!(validate_cli_address("127.0.0.1:1234".parse().unwrap()).is_ok());
        assert!(validate_cli_address("0.0.0.0:1234".parse().unwrap()).is_err());
        assert!(validate_cli_address("224.0.0.1:1234".parse().unwrap()).is_err());
    }

    #[test]
    fn bytes_use_binary_units_with_up_to_three_decimals() {
        assert_eq!(format_bytes(0), "0 bytes");
        assert_eq!(format_bytes(1023), "1023 bytes");
        assert_eq!(format_bytes(1024), "1 KB");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(1234), "1.205 KB");
        assert_eq!(format_bytes(3 * 1024 * 1024 / 2), "1.5 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024 / 2), "1.5 GB");
        assert_eq!(format_duration(Duration::from_millis(250)), "250 ms");
        assert_eq!(format_duration(Duration::from_millis(1250)), "1.25 giây");
        assert_eq!(format_duration(Duration::from_secs(65)), "1 phút 5 giây");
    }

    #[test]
    fn received_files_are_session_scoped_and_pruned_when_deleted() {
        let dir = std::env::temp_dir().join(format!(
            "vishare-received-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.bin");
        std::fs::write(&path, b"hello").unwrap();
        let mut vm = ViewModel::new();
        let progress = TransferProgress::default();
        progress.begin("a.bin", 5);
        vm.backend_event(Event::Accepted(1, progress));
        vm.backend_event(Event::Received {
            file_id: 1,
            path: path.clone(),
            size: 5,
            duration: Duration::from_millis(1250),
        });
        assert_eq!(vm.received.len(), 1);
        assert_eq!(vm.received[0].name, "a.bin");
        assert_eq!(vm.received[0].size, 5);
        assert_eq!(vm.received[0].duration, Duration::from_millis(1250));
        assert_eq!(vm.received[0].path, path);
        assert!(crate::file_service::missing_paths(std::slice::from_ref(&path)).is_empty());
        std::fs::remove_file(&path).unwrap();
        let missing = crate::file_service::missing_paths(std::slice::from_ref(&path));
        assert_eq!(missing, vec![path]);
        assert!(vm.remove_received_paths(&missing));
        assert!(vm.received.is_empty());

        let other = dir.join("b.bin");
        std::fs::write(&other, b"x").unwrap();
        let progress = TransferProgress::default();
        progress.begin("b.bin", 1);
        vm.backend_event(Event::Accepted(2, progress));
        vm.backend_event(Event::Received {
            file_id: 2,
            path: other,
            size: 1,
            duration: Duration::ZERO,
        });
        assert_eq!(vm.received.len(), 1);
        vm.backend_event(Event::Closed);
        assert!(vm.received.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn received_history_is_capped() {
        let mut vm = ViewModel::new();
        for id in 0..RECEIVED_HISTORY_LIMIT + 5 {
            vm.backend_event(Event::Received {
                file_id: id as u64,
                path: PathBuf::from(format!("{id}.bin")),
                size: 1,
                duration: Duration::ZERO,
            });
        }
        assert_eq!(vm.received.len(), RECEIVED_HISTORY_LIMIT);
        assert_eq!(vm.received[0].name, "5.bin");
    }
}
