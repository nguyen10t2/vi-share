use std::{
    collections::VecDeque,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use rune::{AppSpec, FileDialogOptions, Image, ImageCache, TextEdit, Tx, Waker};

use crate::{
    backend::{Backend, Command, Event},
    file_service,
};

use super::view_model::{Action, Effect, ViewModel};

enum Start {
    Host(SocketAddr),
    Client(String),
}

enum AppEvent {
    Started {
        generation: u64,
        result: Result<(Backend, mpsc::Receiver<Event>), String>,
    },
    Backend {
        generation: u64,
        event: Event,
    },
    ReceivePrepared {
        generation: u64,
        id: u64,
        result: Result<PathBuf, String>,
    },
}

type PendingEvents = Arc<Mutex<VecDeque<AppEvent>>>;

pub(super) struct Desktop {
    pub(super) vm: ViewModel,
    pub(super) address: Option<Result<SocketAddr, String>>,
    pub(super) host_input: TextEdit,
    pub(super) invitation_input: TextEdit,
    pub(super) chat_input: TextEdit,
    pub(super) chat_log: TextEdit,
    pub(super) logo: Option<Image>,
    _logo_cache: Option<ImageCache>,
    backend: Option<Backend>,
    pending: PendingEvents,
    waker: Option<Waker>,
    generation: u64,
}

impl Desktop {
    fn new() -> Self {
        let address = rune::extra_args().first().cloned().map(|value| {
            value
                .parse()
                .map_err(|error| format!("Địa chỉ host không hợp lệ: {error}"))
        });
        Self {
            vm: ViewModel::new(),
            address,
            host_input: TextEdit::new(""),
            invitation_input: TextEdit::new(""),
            chat_input: TextEdit::new(""),
            chat_log: TextEdit::new(""),
            logo: None,
            _logo_cache: None,
            backend: None,
            pending: Arc::default(),
            waker: None,
            generation: 0,
        }
    }

    pub(super) fn dispatch(&mut self, action: Action) {
        for effect in self.vm.dispatch(action) {
            self.perform(effect);
        }
    }

    pub(super) fn choose_file(&mut self, tx: &mut Tx) {
        let generation = self.generation;
        tx.open_files(
            FileDialogOptions {
                title: "Chọn file gửi".into(),
                ..Default::default()
            },
            move |s: &mut Self, result, _tx| {
                if s.generation != generation {
                    return;
                }
                match result {
                    Ok(Some(paths)) => {
                        if let Some(path) = paths.into_iter().next() {
                            s.dispatch(Action::SendFile(path));
                        }
                    }
                    Ok(None) => {}
                    Err(error) => s.dispatch(Action::FilePickerFailed(error.to_string())),
                }
            },
        );
    }

    fn perform(&mut self, effect: Effect) {
        match effect {
            Effect::StartHost(address) => self.start(Start::Host(address)),
            Effect::Connect(payload) => self.start(Start::Client(payload)),
            Effect::Backend(command) => match &self.backend {
                Some(backend) => backend.command(command),
                None if matches!(command, Command::Close) => {
                    self.generation = self.generation.wrapping_add(1);
                    self.vm.backend_event(Event::Closed);
                    self.sync_chat_log();
                }
                None => self.vm.start_failed("Phiên kết nối chưa sẵn sàng".into()),
            },
            Effect::PrepareReceive { id, filename } => self.prepare_receive(id, filename),
        }
    }

    fn start(&mut self, start: Start) {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let pending = Arc::clone(&self.pending);
        let waker = self.waker.clone();
        let spawned = thread::Builder::new()
            .name("vishare-desktop-start".into())
            .spawn(move || {
                let result = match start {
                    Start::Host(address) => Backend::host(address, "ViShare Desktop".into()),
                    Start::Client(payload) => Backend::connect(payload, "ViShare Desktop".into()),
                };
                pending
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .push_back(AppEvent::Started { generation, result });
                if let Some(waker) = waker {
                    waker();
                }
            });
        if let Err(error) = spawned {
            self.vm.start_failed(error.to_string());
        }
    }

    fn start_event_pump(
        &mut self,
        generation: u64,
        backend: Backend,
        events: mpsc::Receiver<Event>,
    ) {
        self.backend = Some(backend);
        let pending = Arc::clone(&self.pending);
        let waker = self.waker.clone();
        let spawned = thread::Builder::new()
            .name("vishare-desktop-events".into())
            .spawn(move || {
                let mut closed = false;
                while let Ok(event) = events.recv() {
                    closed = matches!(&event, Event::Closed);
                    pending
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .push_back(AppEvent::Backend { generation, event });
                    if let Some(waker) = &waker {
                        waker();
                    }
                    if closed {
                        break;
                    }
                }
                if !closed {
                    pending
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .push_back(AppEvent::Backend {
                            generation,
                            event: Event::Closed,
                        });
                    if let Some(waker) = waker {
                        waker();
                    }
                }
            });
        if let Err(error) = spawned {
            if let Some(backend) = self.backend.take() {
                backend.command(Command::Close);
            }
            self.vm.start_failed(error.to_string());
        }
    }

    fn prepare_receive(&mut self, id: u64, filename: String) {
        let generation = self.generation;
        let pending = Arc::clone(&self.pending);
        let waker = self.waker.clone();
        let downloads = dirs::download_dir();
        let spawned = thread::Builder::new()
            .name("vishare-receive-path".into())
            .spawn(move || {
                let result = file_service::receive_destination(downloads, &filename)
                    .map_err(|error| error.to_string());
                pending
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .push_back(AppEvent::ReceivePrepared {
                        generation,
                        id,
                        result,
                    });
                if let Some(waker) = waker {
                    waker();
                }
            });
        if let Err(error) = spawned {
            self.dispatch(Action::ReceivePrepared {
                id,
                destination: Err(error.to_string()),
            });
        }
    }

    fn poll(&mut self, _now: f64, tx: &mut Tx) -> bool {
        let events = {
            let mut pending = self
                .pending
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            std::mem::take(&mut *pending)
        };
        let mut changed = false;
        for event in events {
            match event {
                AppEvent::Started { generation, result } if generation == self.generation => {
                    changed = true;
                    match result {
                        Ok((backend, events)) => {
                            self.start_event_pump(generation, backend, events);
                        }
                        Err(error) => self.vm.start_failed(error),
                    }
                }
                AppEvent::Started { result, .. } => {
                    if let Ok((backend, _)) = result {
                        backend.command(Command::Close);
                    }
                }
                AppEvent::Backend { generation, event } if generation == self.generation => {
                    if matches!(&event, Event::Closed) {
                        self.backend = None;
                        self.generation = self.generation.wrapping_add(1);
                        self.chat_input.clear();
                    }
                    if let Event::ChatSent(text) = &event
                        && self.chat_input.text == text.as_str()
                    {
                        self.chat_input.clear();
                    }
                    self.vm.backend_event(event);
                    self.sync_chat_log();
                    changed = true;
                }
                AppEvent::Backend { .. } => {}
                AppEvent::ReceivePrepared {
                    generation,
                    id,
                    result,
                } if generation == self.generation => {
                    self.dispatch(Action::ReceivePrepared {
                        id,
                        destination: result,
                    });
                    changed = true;
                }
                AppEvent::ReceivePrepared { .. } => {}
            }
        }
        changed |= self.vm.sample_progress(Instant::now());
        if self.vm.has_progress() {
            tx.wake_after(Duration::from_millis(250));
        }
        changed
    }

    fn sync_chat_log(&mut self) {
        self.chat_log.text = self
            .vm
            .chat
            .iter()
            .map(|message| {
                format!(
                    "{}: {}",
                    if message.outgoing { "Bạn" } else { "Peer" },
                    message.text
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        if let Some(backend) = &self.backend {
            backend.command(Command::Close);
        }
    }
}

fn setup(state: &mut Desktop, waker: Waker) {
    state.waker = Some(waker.clone());
    let cache = ImageCache::new(waker);
    state.logo = Some(cache.load_scaled(
        include_bytes!("../../assets/icon.png").as_slice(),
        48.0,
        2.0,
    ));
    state._logo_cache = Some(cache);
}

fn poll(state: &mut Desktop, now: f64, tx: &mut Tx) -> bool {
    state.poll(now, tx)
}

fn view(state: &Desktop, cx: &mut rune::Cx<Desktop>) -> rune::El {
    super::view(state, cx)
}

pub(crate) fn run() {
    rune::run(rune::AppSpec {
        fonts: super::fonts::FILES,
        families: super::fonts::FAMILIES,
        setup: Some(setup),
        poll: Some(poll),
        ..AppSpec::new("ViShare", (1080.0, 720.0), Desktop::new, view)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_log_uses_current_view_model_messages() {
        let mut desktop = Desktop::new();
        desktop
            .vm
            .backend_event(Event::ChatReceived("Xin chào".into()));
        desktop.sync_chat_log();
        assert_eq!(desktop.chat_log.text, "Peer: Xin chào");
    }
}
