mod connection;
mod progress;
mod style;
mod transfer;

use std::{
    net::SocketAddr,
    sync::mpsc,
    time::{Duration, Instant},
};

use gpui::{Context, Entity, ScrollHandle, Timer, Window, div, prelude::*, px, rgb};

use gpui_component::{IconName, tooltip::Tooltip};

use self::style::{card, title};

use crate::{
    backend::{Backend, Command, Event},
    invitation_input::InvitationInput,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Connection,
    Transfer,
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Connection => "connection",
            Self::Transfer => "transfer",
        }
    }

    fn has_pending(self, sas: bool, incoming: usize) -> bool {
        match self {
            Self::Connection => sas,
            Self::Transfer => incoming > 0,
        }
    }
}

pub struct Desktop {
    page: Page,
    navigation_timing: Option<(Page, Page, Instant)>,
    address: Option<Result<SocketAddr, String>>,
    host_input: Entity<InvitationInput>,
    backend: Option<Backend>,
    events: Option<mpsc::Receiver<Event>>,
    invitation: Option<String>,
    invitation_scroll: ScrollHandle,
    invitation_input: Entity<InvitationInput>,
    sas: Option<(String, Option<String>)>,
    paired: bool,
    incoming: Vec<(u64, String, u64)>,
    sending: Option<progress::ActiveProgress>,
    receiving: Option<(u64, progress::ActiveProgress)>,
    status: String,
    generation: u64,
}

impl Desktop {
    pub fn new(address: Option<Result<SocketAddr, String>>, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(Duration::from_millis(100)).await;
                if this.update(cx, |this, cx| this.poll(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            page: Page::Connection,
            navigation_timing: None,
            address,
            host_input: cx
                .new(|cx| InvitationInput::with_placeholder("IPv4 LAN, ví dụ 192.168.1.10", cx)),
            backend: None,
            events: None,
            invitation: None,
            invitation_scroll: ScrollHandle::new(),
            invitation_input: cx.new(InvitationInput::new),
            sas: None,
            paired: false,
            incoming: Vec::new(),
            sending: None,
            receiving: None,
            status: "Tạo lời mời hoặc nhập mã mời để kết nối".into(),
            generation: 0,
        }
    }

    fn start(
        &mut self,
        result: Result<(Backend, mpsc::Receiver<Event>), String>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok((backend, events)) => {
                self.generation += 1;
                self.backend = Some(backend);
                self.events = Some(events);
                self.status = "Đang kết nối…".into();
            }
            Err(error) => self.status = format!("Lỗi: {error}"),
        }
        cx.notify();
    }

    fn poll(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        while let Some(events) = &self.events {
            let event = match events.try_recv() {
                Ok(event) => event,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => Event::Closed,
            };
            changed = true;
            match event {
                Event::Invitation(value) => {
                    self.invitation_scroll
                        .set_offset(gpui::point(px(0.), px(0.)));
                    self.invitation = Some(value);
                    self.status = "Sao chép lời mời và gửi cho thiết bị kia".into();
                }
                Event::Sas { code, peer_name } => {
                    self.sas = Some((code, peer_name));
                    self.status = "So sánh mã trên cả hai thiết bị".into();
                }
                Event::Paired => {
                    self.sas = None;
                    self.invitation = None;
                    self.paired = true;
                    self.page = Page::Transfer;
                    self.status = "Đã kết nối".into();
                }
                Event::Incoming {
                    file_id,
                    filename,
                    size,
                } => self.incoming.push((file_id, filename, size)),
                Event::Accepted(file_id, progress) => {
                    self.incoming.retain(|item| item.0 != file_id);
                    self.receiving = Some((file_id, progress::ActiveProgress::new(progress)));
                }
                Event::RequestEnded(file_id) => {
                    self.incoming.retain(|item| item.0 != file_id);
                    if self
                        .receiving
                        .as_ref()
                        .is_some_and(|(id, _)| *id == file_id)
                    {
                        self.receiving = None;
                    }
                }
                Event::SendStarted(progress) => {
                    self.sending = Some(progress::ActiveProgress::new(progress))
                }
                Event::SendFailed(error) => {
                    self.sending = None;
                    self.status = format!("Lỗi: {error}");
                }
                Event::Sent => {
                    self.sending = None;
                    self.status = "Đã gửi file".into();
                }
                Event::Received(path) => {
                    self.receiving = None;
                    self.status = format!("Đã nhận file: {}", path.display());
                }
                Event::Error(error) => self.status = format!("Lỗi: {error}"),
                Event::Closed => {
                    self.backend = None;
                    self.events = None;
                    self.sas = None;
                    self.invitation = None;
                    self.paired = false;
                    self.incoming.clear();
                    self.sending = None;
                    self.receiving = None;
                    self.generation += 1;
                    if !self.status.starts_with("Lỗi:") {
                        self.status = "Đã đóng kết nối".into();
                    }
                }
            }
        }
        let now = Instant::now();
        if let Some(progress) = &mut self.sending {
            changed |= progress.sample(now);
        }
        if let Some((_, progress)) = &mut self.receiving {
            changed |= progress.sample(now);
        }
        if changed {
            cx.notify();
        }
    }

    fn send(&self, command: Command) {
        if let Some(backend) = &self.backend {
            backend.command(command);
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.send(Command::Close);
    }
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let render_start = self.navigation_timing.as_ref().map(|_| Instant::now());
        let mut content = div()
            .id("content")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(style::SPACE_LG)
            .p_6()
            .child(style::title("VI • SHARE"))
            .child(div().text_2xl().child(match self.page {
                Page::Connection => "Kết nối thiết bị",
                Page::Transfer => "Truyền file",
            }))
            .child(style::muted_text(match self.page {
                Page::Connection => "Tạo hoặc nhập lời mời để kết nối an toàn",
                Page::Transfer => "Gửi file và quản lý yêu cầu nhận",
            }))
            .child(
                card().child(title("TRẠNG THÁI")).child(
                    div()
                        .text_color(if self.status.starts_with("Lỗi:") {
                            rgb(0xff8b8b)
                        } else {
                            rgb(0x78ddd4)
                        })
                        .child(self.status.clone()),
                ),
            );
        content = match self.page {
            Page::Connection => self.render_connection(content, cx),
            Page::Transfer => {
                if !self.paired && self.incoming.is_empty() {
                    content = content.child(card().child(style::muted_text(
                        "Kết nối thiết bị trước khi gửi hoặc nhận file.",
                    )));
                }
                self.render_transfer(content, cx)
            }
        };
        let mut rail = div()
            .w(px(56.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(style::SPACE_SM)
            .py_4()
            .border_r_1()
            .border_color(rgb(style::BORDER))
            .bg(rgb(style::RAIL))
            .child(
                div()
                    .pb_4()
                    .text_color(rgb(style::ACCENT))
                    .child(style::icon(IconName::Globe)),
            );
        for (page, id, label, icon) in [
            (
                Page::Connection,
                "nav-connection",
                "Kết nối",
                IconName::Globe,
            ),
            (
                Page::Transfer,
                "nav-transfer",
                "Truyền file",
                IconName::Inbox,
            ),
        ] {
            let selected = self.page == page;
            let pending = page.has_pending(self.sas.is_some(), self.incoming.len());
            rail = rail.child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .justify_center()
                    .items_center()
                    .when(selected, |row| {
                        row.child(
                            div()
                                .absolute()
                                .left_0()
                                .w(px(3.))
                                .h(px(24.))
                                .rounded_r_lg()
                                .bg(rgb(style::ACCENT)),
                        )
                    })
                    .child(
                        div()
                            .id(id)
                            .relative()
                            .size(px(40.))
                            .rounded_lg()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_color(rgb(if selected {
                                style::ACCENT
                            } else {
                                style::TEXT_MUTED
                            }))
                            .when(selected, |item| item.bg(rgb(style::SELECTED)))
                            .hover(|item| item.bg(rgb(style::SELECTED)))
                            .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if tracing::enabled!(target: "vishare_desktop::navigation_timing", tracing::Level::DEBUG) {
                                    this.navigation_timing = (this.page != page)
                                        .then(|| (this.page, page, Instant::now()));
                                }
                                this.page = page;
                                cx.notify();
                            }))
                            .child(style::icon(icon))
                            .when(pending, |item| {
                                item.child(
                                    div()
                                        .absolute()
                                        .top_1()
                                        .right_1()
                                        .size(px(7.))
                                        .rounded_full()
                                        .bg(rgb(style::ACCENT)),
                                )
                            }),
                    ),
            );
        }
        let root = div()
            .id("root")
            .size_full()
            .flex()
            .bg(rgb(style::BACKGROUND))
            .text_color(rgb(style::TEXT))
            .child(rail)
            .child(content);
        if let (Some((from, to, clicked)), Some(render_start)) =
            (self.navigation_timing.take(), render_start)
            && self.page == to
        {
            tracing::debug!(target: "vishare_desktop::navigation_timing",
                    from = from.name(), to = to.name(),
                    click_to_render_end_us = clicked.elapsed().as_micros() as u64,
                    render_method_us = render_start.elapsed().as_micros() as u64,
                    "navigation render");
            window.on_next_frame(move |_, _| {
                tracing::debug!(target: "vishare_desktop::navigation_timing",
                        from = from.name(), to = to.name(),
                        click_to_next_frame_callback_us = clicked.elapsed().as_micros() as u64,
                        "navigation subsequent frame callback");
            });
        }
        root
    }
}

fn button(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    action: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    style::button(id, label).on_click(action)
}

#[cfg(test)]
mod tests {
    use super::Page;

    #[test]
    fn pending_indicators_follow_their_respective_requests() {
        assert!(!Page::Connection.has_pending(false, 2));
        assert!(Page::Connection.has_pending(true, 0));
        assert!(!Page::Transfer.has_pending(true, 0));
        assert!(Page::Transfer.has_pending(false, 1));
    }
}
