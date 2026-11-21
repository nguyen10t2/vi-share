//! Trạng thái toàn cục của data-plane: 1 endpoint + connection hiện hành.
//!
//! PoC P2 chỉ cần đúng 1 endpoint/1 connection tại một thời điểm (KISS).

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use quinn::{Connection, Endpoint};
use tokio::runtime::Runtime;

use super::error::TransportError;

pub struct EndpointState {
    pub endpoint: Endpoint,
    pub connection: Option<Connection>,
    pub server_mode: bool,
}

static RUNTIME: OnceLock<Runtime> = OnceLock::new();
static STATE: Mutex<Option<EndpointState>> = Mutex::new(None);

/// Tokio runtime duy nhất drive quinn (worker thread chạy nền, Kotlin gọi block_on).
pub fn runtime() -> Result<&'static Runtime, TransportError> {
    if let Some(runtime) = RUNTIME.get() {
        return Ok(runtime);
    }
    let runtime = Runtime::new().map_err(|err| TransportError::RuntimeInit(err.to_string()))?;
    Ok(RUNTIME.get_or_init(|| runtime))
}

pub fn with_state<T>(
    f: impl FnOnce(&mut Option<EndpointState>) -> Result<T, TransportError>,
) -> Result<T, TransportError> {
    let mut guard = lock_state();
    f(&mut guard)
}

/// Gọi `f` trên connection hiện hành; lỗi trạng thái chuyển về `E` của người gọi.
pub fn with_connection<T, E>(f: impl FnOnce(&Connection) -> Result<T, E>) -> Result<T, E>
where
    E: From<TransportError>,
{
    let guard = lock_state();
    let state = guard.as_ref().ok_or(TransportError::NotStarted)?;
    let connection = state
        .connection
        .as_ref()
        .ok_or(TransportError::NoConnection)?;
    f(connection)
}

fn lock_state() -> MutexGuard<'static, Option<EndpointState>> {
    // Không để panic tràn qua FFI: bỏ qua poison, giữ state nhất quán.
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}
