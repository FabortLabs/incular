//! Producer-side, body-free error history for the automation inspector.
//! Raw explicit app log messages are never copied into this history.
use incular_devtools_protocol::automation::{
    AutomationErrorRecord, AutomationErrors, MAX_ERRORS, bounded_data,
};
use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Default)]
pub(crate) struct ErrorRing {
    entries: Mutex<VecDeque<AutomationErrorRecord>>,
    dropped: AtomicU64,
}

impl ErrorRing {
    pub(crate) fn record(&self, summary: &str) {
        let Ok(mut entries) = self.entries.try_lock() else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        };
        if entries.len() >= MAX_ERRORS {
            entries.pop_front();
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        entries.push_back(AutomationErrorRecord {
            summary: bounded_data(summary, 512),
        });
    }

    pub(crate) fn drain(&self) -> AutomationErrors {
        let entries = self
            .entries
            .lock()
            .map(|mut rows| rows.drain(..).collect())
            .unwrap_or_default();
        AutomationErrors {
            entries,
            dropped: self.dropped.swap(0, Ordering::AcqRel),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_is_bounded_redacted_and_drained_once() {
        let history = ErrorRing::default();
        for index in 0..MAX_ERRORS + 4 {
            history.record(&format!("error {index}\n{}", "é".repeat(300)));
        }
        let batch = history.drain();
        assert_eq!(batch.entries.len(), MAX_ERRORS);
        assert_eq!(batch.dropped, 4);
        assert!(batch.entries[0].summary.starts_with("error 4 "));
        assert!(
            batch
                .entries
                .iter()
                .all(|entry| entry.summary.len() <= 512 && !entry.summary.contains('\n'))
        );
        assert_eq!(history.drain(), AutomationErrors::default());
    }
}
