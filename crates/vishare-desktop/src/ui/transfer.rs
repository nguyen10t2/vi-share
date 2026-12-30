use rune::{El, ScrollSpec, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::ui::view_model::{Action, IncomingFile};

use super::{app::Desktop, style};

pub(super) fn view(s: &Desktop, k: &Kit) -> El {
    let mut content = col()
        .key("transfer-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .gap(20.0)
        .child(style::title("Truyền file", k))
        .child(style::subtitle(
            "Gửi file trực tiếp, hoặc xem và xử lý yêu cầu nhận.",
            k,
        ));

    if !s.vm.session.paired() {
        return k.scroll_bar(
            content.child(
                style::panel(k)
                    .child(
                        text("Chưa kết nối")
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base),
                    )
                    .child(style::subtitle(
                        "Kết nối thiết bị trước khi gửi hoặc nhận file.",
                        k,
                    )),
            ),
        );
    }

    content = content.child(
        style::panel(k)
            .child(text("GỬI FILE").font(k.ty.ui_medium).color(k.c.text_base))
            .child(style::subtitle(
                "Chọn một file trên thiết bị này để gửi an toàn.",
                k,
            ))
            .child(
                Button::new("Chọn file để gửi")
                    .variant(ButtonVariant::Submit)
                    .disabled(s.vm.sending.is_some())
                    .build(k)
                    .on_press(|s: &mut Desktop, tx: &mut rune::Tx| s.choose_file(tx)),
            ),
    );

    if let Some(progress) = &s.vm.sending {
        content = content.child(progress_card(
            "ĐANG GỬI",
            progress.label(),
            progress.fraction(),
            k,
        ));
    }
    for (_, progress) in &s.vm.receiving {
        content = content.child(progress_card(
            if progress.active {
                "ĐANG NHẬN"
            } else {
                "ĐANG CHỜ NHẬN"
            },
            progress.label(),
            progress.fraction(),
            k,
        ));
    }
    for file in &s.vm.incoming {
        content = content.child(incoming_card(file, k));
    }
    if s.vm.incoming.is_empty() && s.vm.sending.is_none() && s.vm.receiving.is_empty() {
        content = content.child(style::subtitle("Không có file đang chờ.", k));
    }
    k.scroll_bar(content)
}

fn incoming_card(file: &IncomingFile, k: &Kit) -> El {
    let (id, filename, size) = (file.id, file.filename.clone(), file.size);
    style::panel(k)
        .child(
            text("FILE ĐANG CHỜ")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(style::body(format!("{filename} · {size} bytes"), k))
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Chấp nhận")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut Desktop| {
                            s.dispatch(Action::AcceptFile {
                                id,
                                filename: filename.clone(),
                            });
                        })
                        .build(k),
                )
                .child(
                    Button::new("Từ chối")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut Desktop| s.dispatch(Action::RejectFile(id)))
                        .build(k),
                ),
        )
}

fn progress_card(heading: &str, label: String, fraction: Option<f32>, k: &Kit) -> El {
    let progress = fraction.map_or_else(
        || "Đang chuẩn bị…".to_owned(),
        |fraction| format!("{:.0}%", fraction * 100.0),
    );
    style::panel(k)
        .child(text(heading).font(k.ty.ui_medium).color(k.c.text_base))
        .child(style::body(label, k))
        .child(style::subtitle(format!("Tiến độ: {progress}"), k))
}
