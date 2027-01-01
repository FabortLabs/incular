//! Bounded metadata for the DevTools transport; request bodies are never retained.
use serde::Serialize;
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestStatus {
    #[default]
    Pending,
    Completed,
    Failed,
    TimedOut,
    Disconnected,
}

impl RequestStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::TimedOut => "Timed out",
            Self::Disconnected => "Disconnected",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct RequestActivity {
    pub sequence: u64,
    pub request_id: u64,
    pub method: String,
    pub request_bytes: usize,
    pub response_bytes: usize,
    pub elapsed_us: Option<u64>,
    pub status: RequestStatus,
}

#[derive(Default)]
pub struct ActivityLog {
    sequence: u64,
    entries: VecDeque<RequestActivity>,
}

impl ActivityLog {
    pub const CAPACITY: usize = 256;

    pub fn begin(&mut self, request_id: u64, method: &str, request_bytes: usize) -> u64 {
        self.sequence = self.sequence.saturating_add(1);
        if self.entries.len() == Self::CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back(RequestActivity {
            sequence: self.sequence,
            request_id,
            method: method.chars().take(96).collect(),
            request_bytes,
            response_bytes: 0,
            elapsed_us: None,
            status: RequestStatus::Pending,
        });
        self.sequence
    }

    pub fn finish(
        &mut self,
        sequence: u64,
        status: RequestStatus,
        elapsed_us: u64,
        response_bytes: usize,
    ) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.sequence == sequence)
            && entry.status == RequestStatus::Pending
            && status != RequestStatus::Pending
        {
            entry.status = status;
            entry.elapsed_us = Some(elapsed_us);
            entry.response_bytes = response_bytes;
        }
    }

    pub fn entries(&self) -> impl DoubleEndedIterator<Item = &RequestActivity> {
        self.entries.iter()
    }

    /// Clear completed rows while preserving requests still awaiting a response.
    pub fn clear_completed(&mut self) {
        self.entries
            .retain(|entry| entry.status == RequestStatus::Pending);
    }
}

/// Application HTTP requests, distinct from the DevTools transport itself.
#[derive(Default)]
pub struct HttpActivityLog {
    entries: VecDeque<incular_devtools_protocol::http_activity::HttpActivity>,
    local_routes: HashMap<u64, incular_devtools_protocol::http_activity::LocalHttpRoute>,
}

impl HttpActivityLog {
    pub const CAPACITY: usize = 256;

    /// Applies a bounded, validated service event. Completions are complete
    /// snapshots and still work if the pending packet was dropped.
    pub fn apply_json(&mut self, json: &str) -> bool {
        use incular_devtools_protocol::http_activity::{HttpActivity, MAX_HTTP_ACTIVITY_JSON};
        if json.len() > MAX_HTTP_ACTIVITY_JSON {
            return false;
        }
        let Ok(event) = serde_json::from_str::<HttpActivity>(json) else {
            return false;
        };
        self.apply(event)
    }

    /// Local route data stays out of the regular entries/report projection.
    pub fn apply_local_json(&mut self, json: &str) -> bool {
        use incular_devtools_protocol::http_activity::{LocalHttpActivity, MAX_LOCAL_HTTP_JSON};
        if json.len() > MAX_LOCAL_HTTP_JSON {
            return false;
        }
        let Ok(event) = serde_json::from_str::<LocalHttpActivity>(json) else {
            return false;
        };
        if !event.valid() {
            return false;
        }
        let id = event.activity.id;
        if self.apply(event.activity) {
            self.local_routes.insert(id, event.route);
            true
        } else {
            false
        }
    }

    fn apply(&mut self, event: incular_devtools_protocol::http_activity::HttpActivity) -> bool {
        use incular_devtools_protocol::http_activity::HttpPhase;
        if !event.valid() {
            return false;
        }
        if let Some(existing) = self.entries.iter_mut().find(|row| row.id == event.id) {
            if existing.phase != HttpPhase::Pending {
                return false;
            }
            *existing = event;
        } else {
            if self.entries.len() == Self::CAPACITY
                && let Some(removed) = self.entries.pop_front()
            {
                self.local_routes.remove(&removed.id);
            }
            self.entries.push_back(event);
        }
        true
    }

    pub fn entries(
        &self,
    ) -> impl DoubleEndedIterator<Item = &incular_devtools_protocol::http_activity::HttpActivity>
    {
        self.entries.iter()
    }

    pub fn local_route(
        &self,
        id: u64,
    ) -> Option<&incular_devtools_protocol::http_activity::LocalHttpRoute> {
        self.local_routes.get(&id)
    }

    pub fn clear_completed(&mut self) {
        use incular_devtools_protocol::http_activity::HttpPhase;
        self.entries.retain(|row| {
            let keep = row.phase == HttpPhase::Pending;
            if !keep {
                self.local_routes.remove(&row.id);
            }
            keep
        });
    }

    /// Remove rows whose completion can no longer be observed after capture
    /// pauses; this does not imply that the application's request was aborted.
    pub fn clear_pending(&mut self) {
        use incular_devtools_protocol::http_activity::HttpPhase;
        self.entries.retain(|row| {
            let keep = row.phase != HttpPhase::Pending;
            if !keep {
                self.local_routes.remove(&row.id);
            }
            keep
        });
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.local_routes.clear();
    }
}
