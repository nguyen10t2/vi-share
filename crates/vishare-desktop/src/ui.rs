mod app;
mod chat;
mod connection;
mod fonts;
mod style;
mod transfer;
mod view_model;

use rune::{Color, Cx, El, col, el, row, text};

use app::Desktop;
use view_model::{Action, Page};

pub(crate) use app::run;

fn view(s: &Desktop, cx: &mut Cx<Desktop>) -> El {
    let k = rune_theme_opencode::kit(cx.system_dark());
    let verifying = s.vm.session.verification().is_some();
    let sidebar = col()
        .w(220.0)
        .h_full()
        .gap(20.0)
        .padding(16.0)
        .fill(k.c.bg_base)
        .child(s.logo.as_ref().map_or_else(
            || el().size(48.0, 48.0),
            |logo| {
                let pixels = logo.pixels();
                el().size(48.0, 48.0).pixels(pixels)
            },
        ))
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(nav_item(
                    s,
                    Page::Connection,
                    "Kết nối",
                    &rune_theme_opencode::icons::GLOBE,
                    verifying,
                    k,
                ))
                .child(nav_item(
                    s,
                    Page::Transfer,
                    "Truyền file",
                    &rune_theme_opencode::icons::FILE_TREE,
                    !s.vm.incoming.is_empty(),
                    k,
                ))
                .child(nav_item(
                    s,
                    Page::Chat,
                    "Chat",
                    &rune_theme_opencode::icons::COMMENT,
                    s.vm.chat_unread,
                    k,
                )),
        );

    let page = match s.vm.page {
        Page::Connection => connection::view(s, k),
        Page::Transfer => transfer::view(s, k),
        Page::Chat => chat::view(s, k),
    };
    let content = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .child(
            row().w_full().px(28.0).pt(16.0).child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .px(14.0)
                    .py(10.0)
                    .radius(10.0)
                    .fill(k.c.layer_02)
                    .border(1.0, k.c.border_muted)
                    .shadow(2.0, 10.0, k.c.black.alpha(0.35))
                    .child(
                        el().size(7.0, 7.0)
                            .radius(4.0)
                            .fill(style::notice_color(s.vm.notice.kind, k)),
                    )
                    .child(
                        text(s.vm.notice.message.clone())
                            .font(k.ty.ui)
                            .color(style::notice_color(s.vm.notice.kind, k))
                            .text_shadow(0.0, 1.0, 3.0, k.c.black.alpha(0.75))
                            .truncate(),
                    ),
            ),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .px(28.0)
                .pb(28.0)
                .pt(16.0)
                .child(page),
        );
    row()
        .w_full()
        .h_full()
        .fill(k.c.bg_base)
        .child(sidebar)
        .child(style::divider(k))
        .child(content)
}

fn nav_item(
    _s: &Desktop,
    page: Page,
    label: &'static str,
    glyph: &'static rune::Icon,
    pending: bool,
    k: &rune_kit::Kit,
) -> El {
    let selected = _s.vm.page == page;
    let fill = if selected {
        k.c.layer_01
    } else {
        Color::TRANSPARENT
    };
    let ink = if selected {
        k.c.text_base
    } else {
        k.c.text_muted
    };
    let mut item = row()
        .key(match page {
            Page::Connection => "nav-connection",
            Page::Transfer => "nav-transfer",
            Page::Chat => "nav-chat",
        })
        .w_full()
        .gap(10.0)
        .items_center()
        .padding(8.0)
        .radius(6.0)
        .fill(fill)
        .hover(k.c.hover)
        .press(k.c.pressed)
        .role("button")
        .label(label)
        .on_press(move |s: &mut Desktop| s.dispatch(Action::Navigate(page)))
        .child(style::icon(
            glyph,
            16.0,
            if selected {
                k.c.icon_base
            } else {
                k.c.icon_muted
            },
        ))
        .child(text(label).font(k.ty.ui).color(ink).grow(1.0));
    if pending {
        item = item.child(el().size(6.0, 6.0).radius(3.0).fill(k.c.bg_accent));
    }
    item
}
