//! FFI surface cho Kotlin (UniFFI). Lớp mỏng — logic nằm trong `vishare-core`.

mod api;
mod error;
mod session;

pub use api::*;
pub use error::FfiError;
pub use session::{CompletedInfo, IncomingInfo, ProgressInfo, RejectReasonFfi, Session};

uniffi::setup_scaffolding!();
