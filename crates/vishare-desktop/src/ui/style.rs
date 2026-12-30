use rune::{Color, El, Family, Icon, TextStyle, col, el, icon as rune_icon, text};
use rune_kit::Kit;

pub(super) fn title(label: &str, k: &Kit) -> El {
    text(label)
        .font(TextStyle::new(22.0, 600.0).lh(30.0).tracking(-0.2))
        .color(k.c.text_base)
}

pub(super) fn subtitle(label: impl Into<String>, k: &Kit) -> El {
    text(label.into())
        .font(TextStyle::new(13.0, 440.0).lh(20.0))
        .color(k.c.text_muted)
}

pub(super) fn body(label: impl Into<String>, k: &Kit) -> El {
    text(label.into())
        .font(TextStyle::new(14.0, 440.0).lh(20.0))
        .color(k.c.text_base)
        .wrap()
}

pub(super) fn mono(label: impl Into<String>, k: &Kit) -> El {
    let mut font = TextStyle::new(13.0, 440.0).lh(20.0);
    font.family = Family::Mono;
    text(label.into())
        .font(font)
        .color(k.c.text_base)
        .wrap_anywhere()
}

pub(super) fn panel(k: &Kit) -> El {
    col()
        .w_full()
        .gap(12.0)
        .padding(16.0)
        .radius(8.0)
        .fill(k.c.layer_01)
}

pub(super) fn divider(k: &Kit) -> El {
    el().w(1.0).h_full().fill(k.c.border_muted)
}

pub(super) fn icon(glyph: &'static Icon, size: f32, color: Color) -> El {
    rune_icon(glyph, size).color(color)
}

pub(super) fn notice_color(kind: super::view_model::NoticeKind, k: &Kit) -> Color {
    match kind {
        super::view_model::NoticeKind::Info => k.c.text_muted,
        super::view_model::NoticeKind::Success => k.c.success.fg,
        super::view_model::NoticeKind::Error => k.c.danger.fg,
    }
}
