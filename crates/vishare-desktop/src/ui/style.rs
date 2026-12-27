use gpui::{Div, ElementId, Pixels, SharedString, Styled, div, prelude::*, px, rgb};
use gpui_component::{
    Icon, IconName,
    button::{Button, ButtonVariants},
};

pub const BACKGROUND: u32 = 0x10141b;
pub const RAIL: u32 = 0x151b23;
pub const SELECTED: u32 = 0x25343b;
pub const CARD: u32 = 0x1a222c;
pub const BORDER: u32 = 0x2c3945;
pub const TEXT: u32 = 0xe8edf2;
pub const TEXT_MUTED: u32 = 0x93a1b2;
pub const ACCENT: u32 = 0x43d7d0;

pub const SPACE_SM: Pixels = px(8.0);
pub const SPACE_MD: Pixels = px(12.0);
pub const SPACE_LG: Pixels = px(16.0);

pub fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(SPACE_MD)
        .w_full()
        .p(SPACE_LG)
        .rounded_lg()
        .border_1()
        .border_color(rgb(BORDER))
        .bg(rgb(CARD))
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).primary()
}

pub fn text(label: impl Into<SharedString>) -> Div {
    div().text_color(rgb(TEXT)).child(label.into())
}

pub fn muted_text(label: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .text_color(rgb(TEXT_MUTED))
        .child(label.into())
}

pub fn title(label: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(rgb(ACCENT)).child(label.into())
}

pub fn icon(name: IconName) -> Icon {
    Icon::new(name)
}
