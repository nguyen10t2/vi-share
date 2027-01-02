mod backend;
mod file_service;
mod ui;

use tracing_subscriber::{filter::filter_fn, prelude::*};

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
    if let Err(error) = rune::set_app_icon(include_bytes!("../assets/icon.png").as_slice().to_vec())
    {
        tracing::warn!(%error, "could not set desktop app icon");
    }
    ui::run();
}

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
