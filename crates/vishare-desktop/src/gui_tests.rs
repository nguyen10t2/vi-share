use gpui::{ClipboardItem, Modifiers, TestAppContext, point, px};

use crate::invitation_input::{self, InvitationInput};

#[test]
fn input_click_and_paste() {
    let mut cx = TestAppContext::single();
    cx.update(invitation_input::init);
    let (input, cx) = cx.add_window_view(|_, cx| InvitationInput::new(cx));
    cx.simulate_click(point(px(10.), px(10.)), Modifiers::none());
    cx.write_to_clipboard(ClipboardItem::new_string("test invitation".into()));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-v"
    });
    cx.read(|app| assert_eq!(input.read(app).text(), "test invitation"));
}
