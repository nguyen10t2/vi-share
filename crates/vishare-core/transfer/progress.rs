use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Tiến độ transfer realtime — Rust ghi, FFI đọc, Kotlin poll mỗi 300ms.
#[derive(Clone, Default)]
pub struct TransferProgress {
    inner: Arc<ProgressInner>,
}

struct ProgressInner {
    sent: AtomicU64,
    total: AtomicU64,
    active: AtomicBool,
    name: std::sync::Mutex<String>,
}

impl Default for ProgressInner {
    fn default() -> Self {
        Self {
            sent: AtomicU64::new(0),
            total: AtomicU64::new(0),
            active: AtomicBool::new(false),
            name: std::sync::Mutex::new(String::new()),
        }
    }
}

impl TransferProgress {
    pub fn mark_active(&self) {
        self.inner.active.store(true, Ordering::Relaxed);
    }

    pub fn is_active(&self) -> bool {
        self.inner.active.load(Ordering::Relaxed)
    }

    pub fn begin(&self, filename: &str, total: u64) {
        self.inner.sent.store(0, Ordering::Relaxed);
        self.inner.total.store(total, Ordering::Relaxed);
        *self.inner.name.lock().unwrap() = filename.to_owned();
    }

    pub fn add(&self, bytes: u64) {
        self.inner.sent.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> (String, u64, u64) {
        (
            self.inner.name.lock().unwrap().clone(),
            self.inner.sent.load(Ordering::Relaxed),
            self.inner.total.load(Ordering::Relaxed),
        )
    }
}
