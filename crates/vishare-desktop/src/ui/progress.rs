use std::time::Instant;

use vishare_core::transfer::TransferProgress;

pub(super) struct ActiveProgress {
    source: TransferProgress,
    previous: Option<(u64, Instant)>,
    pub(super) filename: String,
    pub(super) bytes: u64,
    pub(super) total: u64,
    pub(super) speed: u64,
}

impl ActiveProgress {
    pub(super) fn new(source: TransferProgress) -> Self {
        Self {
            source,
            previous: None,
            filename: String::new(),
            bytes: 0,
            total: 0,
            speed: 0,
        }
    }

    pub(super) fn sample(&mut self, now: Instant) -> bool {
        let (filename, bytes, total) = self.source.snapshot();
        if filename.is_empty() {
            return false;
        }
        if self.filename != filename {
            self.previous = None;
        }
        let speed = self
            .previous
            .and_then(|(last, at)| {
                let elapsed = now.checked_duration_since(at)?.as_nanos();
                if elapsed == 0 || bytes < last {
                    return None;
                }
                Some(
                    ((bytes - last) as u128 * 1_000_000_000 / elapsed).min(u64::MAX as u128) as u64,
                )
            })
            .unwrap_or(0);
        self.previous = Some((bytes, now));
        let changed = self.filename != filename
            || self.bytes != bytes
            || self.total != total
            || self.speed != speed;
        self.filename = filename;
        self.bytes = bytes;
        self.total = total;
        self.speed = speed;
        changed
    }

    pub(super) fn fraction(&self) -> Option<f32> {
        (self.total > 0).then(|| (self.bytes.min(self.total) as f64 / self.total as f64) as f32)
    }

    pub(super) fn label(&self) -> String {
        if self.filename.is_empty() {
            return "Đang chuẩn bị…".into();
        }
        if self.total == 0 {
            return format!(
                "{} · {} bytes · Không rõ tổng kích thước · {} bytes/s",
                self.filename, self.bytes, self.speed
            );
        }
        let percent = ((self.bytes as u128 * 100 / self.total as u128).min(100)) as u64;
        format!(
            "{} · {} / {} bytes · {}% · {} bytes/s",
            self.filename, self.bytes, self.total, percent, self.speed
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn samples_speed_and_resets_for_new_transfers() {
        let source = TransferProgress::default();
        let now = Instant::now();
        let mut progress = ActiveProgress::new(source.clone());
        assert!(!progress.sample(now));
        source.begin("file", 100);
        assert!(progress.sample(now));
        source.add(50);
        assert!(progress.sample(now + Duration::from_secs(2)));
        assert_eq!(progress.speed, 25);
        assert!(progress.label().contains("50%"));
        source.begin("empty", 0);
        source.add(75);
        assert!(progress.sample(now + Duration::from_secs(3)));
        assert_eq!(progress.speed, 0);
        assert!(!progress.label().contains('%'));
        let mut next = ActiveProgress::new(source);
        next.sample(now + Duration::from_secs(4));
        assert_eq!(next.speed, 0);
    }

    #[test]
    fn fraction_handles_unknown_zero_partial_and_overflow() {
        let source = TransferProgress::default();
        let mut progress = ActiveProgress::new(source.clone());
        assert_eq!(progress.fraction(), None);
        source.begin("empty", 0);
        progress.sample(Instant::now());
        assert_eq!(progress.fraction(), None);
        source.begin("file", 100);
        source.add(25);
        progress.sample(Instant::now());
        assert_eq!(progress.fraction(), Some(0.25));
        source.add(u64::MAX - 25);
        progress.sample(Instant::now());
        assert_eq!(progress.fraction(), Some(1.0));
    }

    #[test]
    fn percentage_is_clamped_and_arithmetic_does_not_overflow() {
        let source = TransferProgress::default();
        source.begin("large", 1);
        source.add(u64::MAX);
        let mut progress = ActiveProgress::new(source);
        progress.sample(Instant::now());
        assert!(progress.label().contains("100%"));
    }
}
