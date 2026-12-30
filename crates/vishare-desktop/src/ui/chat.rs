use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextArea, TextInput};

use crate::ui::view_model::Action;

use super::{app::Desktop, style};

pub(super) fn view(s: &Desktop, k: &Kit) -> El {
    let content = col()
        .w_full()
        .gap(20.0)
        .child(style::title("Chat", k))
        .child(style::subtitle(
            "Tin nhắn chỉ tồn tại trong phiên kết nối hiện tại.",
            k,
        ));
    if !s.vm.session.paired() {
        return content.child(
            style::panel(k)
                .child(
                    text("Chưa kết nối")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(style::subtitle("Kết nối thiết bị trước khi trò chuyện.", k)),
        );
    }

    let transcript = TextArea::new(&s.chat_log)
        .label("Lịch sử trò chuyện")
        .read_only(true)
        .max_height(360.0)
        .scroll_bar(true)
        .build(k)
        .key("chat-history");
    let input = TextInput::new(&s.chat_input)
        .label("Tin nhắn")
        .placeholder("Nhập tin nhắn")
        .on_edit(|s: &mut Desktop| &mut s.chat_input)
        .build(k)
        .key("chat-input");
    let send = Button::new(if s.vm.chat_sending {
        "Đang gửi…"
    } else {
        "Gửi tin nhắn"
    })
    .variant(ButtonVariant::Submit)
    .disabled(s.vm.chat_sending)
    .on_press(|s: &mut Desktop| {
        s.dispatch(Action::SendChat(s.chat_input.text.clone()));
    })
    .build(k);

    content.child(
        style::panel(k)
            .child(text("TIN NHẮN").font(k.ty.ui_medium).color(k.c.text_base))
            .child(transcript)
            .child(input)
            .child(row().child(send)),
    )
}
