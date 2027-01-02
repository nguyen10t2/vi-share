use rune::{El, TextStyle, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use crate::ui::view_model::{Action, SessionPhase};

use super::{app::Desktop, style};

pub(super) fn view(s: &Desktop, k: &Kit) -> El {
    let mut content = col()
        .w_full()
        .gap(20.0)
        .child(style::title("Kết nối thiết bị", k))
        .child(style::subtitle(
            "Tạo lời mời an toàn hoặc kết nối với thiết bị đã gửi mã mời.",
            k,
        ));

    let body = match &s.vm.session {
        SessionPhase::Disconnected => disconnected(s, k),
        SessionPhase::StartingHost => waiting("Đang tạo lời mời…", "Mở cổng kết nối an toàn.", k),
        SessionPhase::Hosting { invitation } => hosting(s, invitation, k),
        SessionPhase::Connecting => {
            waiting("Đang kết nối…", "Đang thiết lập phiên với thiết bị kia.", k)
        }
        SessionPhase::Verifying { code, peer_name } => verifying(code, peer_name.as_deref(), k),
        SessionPhase::Confirming => waiting(
            "Đang chờ xác nhận",
            "Thiết bị kia cần xác nhận cùng mã bảo mật.",
            k,
        ),
        SessionPhase::Paired => waiting(
            "Đã kết nối",
            "Thiết bị đã ghép đôi. Bạn có thể chuyển file hoặc trò chuyện.",
            k,
        ),
        SessionPhase::Closing => waiting("Đang đóng kết nối…", "Đang kết thúc phiên an toàn.", k),
    };
    content = content.child(body);
    if s.vm.session.has_backend() {
        content = content.child(
            Button::new("Đóng kết nối")
                .variant(ButtonVariant::GhostMuted)
                .on_press(|s: &mut Desktop| s.dispatch(Action::Close))
                .build(k),
        );
    }
    content
}

fn disconnected(s: &Desktop, k: &Kit) -> El {
    let host_input = TextInput::new(&s.host_input)
        .label("IPv4 LAN của máy này")
        .placeholder("192.168.1.10")
        .on_edit(|s: &mut Desktop| &mut s.host_input)
        .build(k)
        .key("host-address");
    let invitation_input = TextInput::new(&s.invitation_input)
        .label("Mã mời")
        .placeholder("Dán mã mời từ thiết bị kia")
        .on_edit(|s: &mut Desktop| &mut s.invitation_input)
        .build(k)
        .key("invitation");

    let mut host_actions = row()
        .gap(8.0)
        .child(
            Button::new("Tạo lời mời LAN")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut Desktop| {
                    s.dispatch(Action::HostLan(s.host_input.text.clone()));
                })
                .build(k),
        )
        .child(
            Button::new("Thử trên máy này")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Desktop| s.dispatch(Action::HostLocal))
                .build(k),
        );
    if s.address.is_some() {
        host_actions = host_actions.child(
            Button::new("Dùng địa chỉ dòng lệnh")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Desktop| match s.address.clone() {
                    Some(Ok(address)) => s.dispatch(Action::HostCli(address)),
                    Some(Err(error)) => s.dispatch(Action::StartFailed(error)),
                    None => {}
                })
                .build(k),
        );
    }

    col()
        .gap(14.0)
        .child(
            style::panel(k)
                .child(
                    text("TẠO LỜI MỜI")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(style::subtitle(
                    "Chọn địa chỉ IPv4 trong cùng mạng với thiết bị kia. Cổng được chọn tự động.",
                    k,
                ))
                .child(host_input)
                .child(host_actions),
        )
        .child(
            style::panel(k)
                .child(
                    text("NHẬP LỜI MỜI")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(invitation_input)
                .child(
                    Button::new("Kết nối")
                        .variant(ButtonVariant::Submit)
                        .on_press(|s: &mut Desktop| {
                            s.dispatch(Action::Connect(s.invitation_input.text.clone()));
                        })
                        .build(k),
                ),
        )
}

fn hosting(_s: &Desktop, invitation: &str, k: &Kit) -> El {
    let invitation = invitation.to_owned();
    style::panel(k)
        .child(
            text("LỜI MỜI CỦA BẠN")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(style::subtitle(
            "Gửi mã này cho thiết bị bạn tin tưởng. Mã mời có thời hạn.",
            k,
        ))
        .child(style::mono(invitation.clone(), k))
        .child(
            Button::new("Sao chép lời mời")
                .variant(ButtonVariant::Submit)
                .build(k)
                .on_press(move |_: &mut Desktop, tx: &mut rune::Tx| {
                    tx.copy(invitation.clone());
                }),
        )
}

fn verifying(code: &str, peer_name: Option<&str>, k: &Kit) -> El {
    let peer = peer_name.unwrap_or("thiết bị khác");
    style::panel(k)
        .child(
            text("XÁC MINH THIẾT BỊ")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(style::subtitle(
            "So sánh mã trên cả hai thiết bị trước khi tiếp tục.",
            k,
        ))
        .child(
            text(code)
                .font(TextStyle::new(28.0, 600.0).lh(36.0).tracking(1.0))
                .color(k.c.text_base),
        )
        .child(style::body(format!("Thiết bị: {peer}"), k))
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Mã trùng khớp")
                        .variant(ButtonVariant::Submit)
                        .on_press(|s: &mut Desktop| s.dispatch(Action::ConfirmSas(true)))
                        .build(k),
                )
                .child(
                    Button::new("Mã không khớp")
                        .variant(ButtonVariant::Danger)
                        .on_press(|s: &mut Desktop| s.dispatch(Action::ConfirmSas(false)))
                        .build(k),
                ),
        )
}

fn waiting(title: &str, description: &str, k: &Kit) -> El {
    style::panel(k)
        .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
        .child(style::subtitle(description, k))
}
