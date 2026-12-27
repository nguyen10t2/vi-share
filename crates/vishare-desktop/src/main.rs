mod backend;
mod invitation_input;
mod ui;

use gpui::{App, Application, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_component::Root;
use tracing_subscriber::{filter::filter_fn, prelude::*};

fn desktop_target(target: &str) -> bool {
    target == "vishare_desktop" || target.starts_with("vishare_desktop::")
}

#[cfg(test)]
mod tests {
    use super::desktop_target;

    #[test]
    fn only_desktop_targets_are_allowed() {
        assert!(desktop_target("vishare_desktop"));
        assert!(desktop_target("vishare_desktop::backend"));
        assert!(!desktop_target("vishare_desktop_dependency"));
        assert!(!desktop_target("vishare_core"));
        assert!(!desktop_target("tokio"));
    }
}

fn main() {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("vishare_desktop=info")),
        )
        .with(
            tracing_subscriber::fmt::layer()
                .with_filter(filter_fn(|metadata| desktop_target(metadata.target()))),
        )
        .init();
    let address = std::env::args().nth(1).map(|value| {
        value
            .parse()
            .map_err(|e| format!("Địa chỉ host không hợp lệ: {e}"))
    });
    Application::new()
        .with_assets(gpui_component_assets::Assets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            invitation_input::init(cx);
            let bounds = Bounds::centered(None, size(px(600.0), px(500.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| {
                    let view = cx.new(|cx| ui::Desktop::new(address, cx));
                    cx.new(|cx| Root::new(view, window, cx))
                },
            )
            .expect("failed to open desktop window");
            cx.activate(true);
        });
}

#[cfg(test)]
mod gui_tests;
