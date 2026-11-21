//! FFI surface cho Kotlin (UniFFI). Lớp mỏng — logic nằm trong `vishare-core`.

mod api;
mod error;

pub use api::*;
pub use error::FfiError;

uniffi::setup_scaffolding!();
