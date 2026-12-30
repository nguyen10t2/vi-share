use std::{
    collections::VecDeque,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    time::Instant,
};

use vishare_core::transfer::TransferProgress;

use crate::backend::{Command, Event};

const CHAT_HISTORY_LIMIT: usize = 200;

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
        if self.total == 0 {
            return format!(
                "{} · {} bytes · Không rõ tổng kích thước · {} bytes/s",
                self.filename, self.bytes, self.speed
            );
        }
        let percent = ((self.bytes as u128 * 100 / self.total as u128).min(100)) as u64;
        format!(
            "{} · {} / {} bytes · {}% · {} bytes/s",
            self.filename, self.bytes, self.total, percent, self.speed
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
}

pub enum Effect {
    StartHost(SocketAddr),
    Connect(String),
    Backend(Command),
    PrepareReceive { id: u64, filename: String },
}

#[derive(Default)]
pub struct ViewModel {
    pub page: Page,
    pub session: SessionPhase,
    pub incoming: Vec<IncomingFile>,
    pub sending: Option<ActiveProgress>,
    pub receiving: Vec<(u64, ActiveProgress)>,
    pub chat: VecDeque<ChatMessage>,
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
        }
    }

    pub fn start_failed(&mut self, error: String) {
        self.session = SessionPhase::Disconnected;
        self.notice = Notice::error(format!("Lỗi: {error}"));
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
            Event::ChatReceived(text) => self.push_chat(false, text),
            Event::ChatFailed(error) => {
                self.chat_sending = false;
                self.notice = Notice::error(format!("Lỗi chat: {error}"));
            }
            Event::Received(file_id, path) => {
                self.receiving.retain(|(id, _)| *id != file_id);
                self.notice = Notice::success(format!("Đã nhận file: {}", path.display()));
            }
            Event::Error(error) => self.notice = Notice::error(format!("Lỗi: {error}")),
            Event::Closed => {
                self.session = SessionPhase::Disconnected;
                self.incoming.clear();
                self.sending = None;
                self.receiving.clear();
                self.chat.clear();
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

    fn start_host(&mut self, address: SocketAddr) -> Vec<Effect> {
        self.session = SessionPhase::StartingHost;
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
}
