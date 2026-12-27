use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use gpui::{ClipboardItem, Context, div, prelude::*, px, rgb};
use gpui_component::{
    IconName,
    scroll::{Scrollbar, ScrollbarShow},
    tooltip::Tooltip,
};

use super::{Backend, Command, Desktop, button, card, style, title};

impl Desktop {
    pub(super) fn render_connection(
        &mut self,
        mut root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        if self.backend.is_none() {
            root = root
                .child(
                    card()
                        .child(title("TẠO LỜI MỜI"))
                        .child(style::text("IPv4 LAN của máy này"))
                        .child(style::muted_text("Chọn địa chỉ IPv4 trên cùng mạng với thiết bị kia. Cổng được chọn tự động."))
                        .child(self.host_input.clone())
                        .child(button("host-lan", "Tạo lời mời LAN", cx.listener(|this, _, _, cx| {
                            let result = lan_address(this.host_input.read(cx).text())
                                .and_then(|addr| Backend::host(addr, "ViShare Desktop".into()));
                            this.start(result, cx);
                        })))
                        .child(style::muted_text("Thử trên cùng máy: chỉ dùng 127.0.0.1, thiết bị khác không kết nối được."))
                        .child(button("host-local", "Thử trên máy này", cx.listener(|this, _, _, cx| {
                            this.start(Backend::host(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)), "ViShare Desktop".into()), cx);
                        })))
                        .when(self.address.is_some(), |card| card.child(button("host-cli", "Dùng địa chỉ dòng lệnh", cx.listener(|this, _, _, cx| {
                            let result = this.address.clone().expect("CLI address exists")
                                .and_then(validate_cli_address)
                                .and_then(|addr| Backend::host(addr, "ViShare Desktop".into()));
                            this.start(result, cx);
                        })))),
                )
                .child(
                    card()
                        .child(title("NHẬP LỜI MỜI"))
                        .child(style::muted_text("Dán mã mời nhận được từ thiết bị khác."))
                        .child(self.invitation_input.clone())
                        .child(button(
                            "connect",
                            "Kết nối",
                            cx.listener(|this, _, _, cx| {
                                let text = this.invitation_input.read(cx).text().trim().to_string();
                                let result = if text.is_empty() {
                                    Err("Vui lòng nhập hoặc dán mã mời".to_string())
                                } else {
                                    Backend::connect(text, "ViShare Desktop".into())
                                };
                                this.start(result, cx);
                            }),
                        )),
                );
        } else {
            root = root.child(button(
                "close",
                "Đóng kết nối",
                cx.listener(|this, _, _, _| this.send(Command::Close)),
            ));
        }
        if let Some(invitation) = &self.invitation {
            let invitation = invitation.clone();
            root = root.child(
                card()
                    .child(title("LỜI MỜI CỦA BẠN"))
                    .child(
                        div()
                            .relative()
                            .min_w_0()
                            .h(px(60.))
                            .rounded_lg()
                            .bg(rgb(style::BACKGROUND))
                            .child(
                                div()
                                    .id("invitation-code")
                                    .w_full()
                                    .h(px(48.))
                                    .flex()
                                    .items_center()
                                    .overflow_x_scroll()
                                    .track_scroll(&self.invitation_scroll)
                                    .pl_3()
                                    .child(
                                        div()
                                            .whitespace_nowrap()
                                            .pr(px(52.))
                                            .child(invitation.clone()),
                                    ),
                            )
                            .child(
                                div().absolute().top_0().left_0().w_full().h_full().child(
                                    Scrollbar::horizontal(&self.invitation_scroll)
                                        .id("invitation-scrollbar")
                                        .scrollbar_show(ScrollbarShow::Always),
                                ),
                            )
                            .child(
                                div()
                                    .id("copy")
                                    .absolute()
                                    .right_0()
                                    .top(px(6.))
                                    .w(px(40.))
                                    .h(px(48.))
                                    .bg(rgb(style::BACKGROUND))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_lg()
                                    .cursor_pointer()
                                    .hover(|item| item.bg(rgb(style::SELECTED)))
                                    .tooltip(|window, cx| {
                                        Tooltip::new("Sao chép lời mời").build(window, cx)
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            invitation.clone(),
                                        ));
                                        this.status = "Đã sao chép mã mời vào clipboard".into();
                                        cx.notify();
                                    }))
                                    .child(style::icon(IconName::Copy)),
                            ),
                    )
                    .child(style::muted_text("Cuộn ngang để xem toàn bộ mã mời."))
                    .child(style::muted_text(
                        "Mã mời có thời hạn; nếu hết hạn, hãy tạo lời mời mới.",
                    ))
                    .child(style::muted_text(
                        "Giữ mã mời riêng tư, chỉ gửi cho người bạn tin tưởng.",
                    )),
            );
        }
        if let Some((code, peer)) = &self.sas {
            root = root.child(
                card()
                    .child(title("XÁC MINH THIẾT BỊ"))
                    .child(style::muted_text(
                        "So sánh mã trên cả hai thiết bị trước khi tiếp tục.",
                    ))
                    .child(format!(
                        "Mã SAS: {code} — {}",
                        peer.as_deref().unwrap_or("thiết bị khác")
                    ))
                    .child(button(
                        "confirm",
                        "Mã trùng khớp",
                        cx.listener(|this, _, _, cx| {
                            this.send(Command::ConfirmSas(true));
                            this.sas = None;
                            this.status = "Đang chờ xác nhận từ thiết bị kia…".into();
                            cx.notify();
                        }),
                    ))
                    .child(button(
                        "reject-sas",
                        "Mã không khớp",
                        cx.listener(|this, _, _, cx| {
                            this.send(Command::ConfirmSas(false));
                            this.sas = None;
                            cx.notify();
                        }),
                    )),
            );
        }
        root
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
    fn host_address_validation() {
        assert_eq!(
            lan_address(" 192.168.1.10 ").unwrap(),
            "192.168.1.10:0".parse().unwrap()
        );
        for ip in [
            "",
            "0.0.0.0",
            "127.0.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "not an ip",
        ] {
            assert!(lan_address(ip).is_err(), "{ip}");
        }
        assert!(validate_cli_address("0.0.0.0:1234".parse().unwrap()).is_err());
        assert!(validate_cli_address("127.0.0.1:1234".parse().unwrap()).is_ok());
    }
}
