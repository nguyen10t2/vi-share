use rune::{El, Icon, Tx, col, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit, TextInput};

use crate::ui::view_model::Action;

use super::{app::Desktop, style};

const CHAT_BUBBLE_MAX_WIDTH: f32 = 420.0;

static SEND_ICON: Icon = Icon {
    name: "chat-send",
    view: 24.0,
    body: r#"<path d="M22 2 11 13" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/><path d="m22 2-7 20-4-9-9-4Z" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub(super) fn view(s: &Desktop, k: &Kit) -> El {
    let content = col()
        .w_full()
        .h_full()
        .min_h(0.0)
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

    let mut transcript = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .padding(12.0)
        .radius(8.0)
        .fill(k.c.bg_base)
        .justify_end()
        .scroll(rune::ScrollSpec::stick_bottom())
        .key("chat-history");
    if s.vm.chat.is_empty() {
        transcript = transcript.child(style::subtitle(
            "Chưa có tin nhắn. Hãy bắt đầu trò chuyện.",
            k,
        ));
    }
    for (index, message) in s.vm.chat.iter().enumerate() {
        let sender = if message.outgoing { "Bạn" } else { "Peer" };
        let bubble = col()
            .padding(10.0)
            .radius(12.0)
            .fill(k.c.layer_02)
            .max_w(CHAT_BUBBLE_MAX_WIDTH)
            .child(
                text(format!("{sender}: {}", message.text))
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .wrap_anywhere()
                    .selectable(true),
            );
        let message_row = row().w_full();
        let message_row = if message.outgoing {
            message_row.justify_end()
        } else {
            message_row.justify_start()
        };
        transcript =
            transcript.child(message_row.child(bubble.key(format!("chat-message-{index}"))));
    }
    let transcript = k.scroll_bar(transcript);

    let input = TextInput::new(&s.chat_input)
        .label("Tin nhắn")
        .placeholder("Nhập tin nhắn")
        .on_edit(|s: &mut Desktop| &mut s.chat_input)
        .on_submit(|s: &mut Desktop, _tx: &mut Tx| {
            s.dispatch(Action::SendChat(s.chat_input.text.clone()));
        })
        .build(k)
        .key("chat-input")
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let send = IconButton::new(&SEND_ICON)
        .label("Gửi tin nhắn")
        .variant(IconButtonVariant::Submit)
        .disabled(s.vm.chat_sending || s.chat_input.text.trim().is_empty())
        .on_press(|s: &mut Desktop| {
            s.dispatch(Action::SendChat(s.chat_input.text.clone()));
        })
        .build(k);

    content.child(
        style::panel(k)
            .grow(1.0)
            .min_h(0.0)
            .child(text("TIN NHẮN").font(k.ty.ui_medium).color(k.c.text_base))
            .child(transcript)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(input)
                    .child(send),
            ),
    )
}
