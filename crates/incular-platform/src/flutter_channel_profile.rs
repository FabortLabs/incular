//! Opt-in statistics for Flutter-compatible platform channel transport.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

use crate::FlutterPlatformMessenger;

const MAX_PROFILED_CHANNELS: usize = 128;

/// Counts for one channel in a profiling interval. No payloads are retained.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlatformChannelStats {
    pub requests: u64,
    pub sent_bytes: u64,
    pub replies: u64,
    pub received_bytes: u64,
    pub transport_errors: u64,
}

/// A drained profiling interval, busiest channels first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlatformChannelProfile {
    pub channels: Vec<(&'static str, PlatformChannelStats)>,
    /// Requests not tracked after the per-interval channel limit was reached.
    pub untracked_requests: u64,
}

#[derive(Default)]
struct ProfileData {
    channels: BTreeMap<&'static str, PlatformChannelStats>,
    untracked_requests: u64,
}

#[derive(Default)]
struct ProfileState {
    // Low bit marks enabled. A transition retires earlier in-flight tokens.
    mode: Cell<u64>,
    data: RefCell<ProfileData>,
}

/// Controls profiling for a local messenger. Disabled by default. Observing a
/// request tracks its byte length and result only, never its content.
#[derive(Clone, Default)]
pub struct PlatformChannelProfiler(Rc<ProfileState>);

impl PlatformChannelProfiler {
    /// The UI thread's own profiler, which the `profilePlatformChannels`
    /// service extension switches. Give it to every messenger a tool should
    /// see.
    #[must_use]
    pub fn shared() -> Self {
        thread_local! {
            static SHARED: PlatformChannelProfiler = PlatformChannelProfiler::default();
        }
        SHARED.with(Self::clone)
    }

    #[must_use]
    pub fn enabled(&self) -> bool {
        self.0.mode.get() & 1 != 0
    }

    /// Sets profiling mode, leaving observed interval counters available
    /// until drained. Replies from a retired interval are not recorded.
    pub fn set_enabled(&self, enabled: bool) -> bool {
        if self.enabled() == enabled {
            return false;
        }
        self.0.mode.set(self.0.mode.get().wrapping_add(1));
        true
    }

    /// Drains aggregate stats in descending total byte order; ties sort by
    /// channel name. No background job or frame is scheduled.
    #[must_use]
    pub fn take_profile(&self) -> PlatformChannelProfile {
        self.0.mode.set(self.0.mode.get().wrapping_add(2));
        let data = std::mem::take(&mut *self.0.data.borrow_mut());
        let mut channels: Vec<_> = data.channels.into_iter().collect();
        channels.sort_unstable_by(|(name_a, a), (name_b, b)| {
            b.sent_bytes
                .saturating_add(b.received_bytes)
                .cmp(&a.sent_bytes.saturating_add(a.received_bytes))
                .then_with(|| name_a.cmp(name_b))
        });
        PlatformChannelProfile {
            channels,
            untracked_requests: data.untracked_requests,
        }
    }

    fn begin(&self, channel: &'static str, size: usize) -> Option<u64> {
        let mode = self.0.mode.get();
        if mode & 1 == 0 {
            return None;
        }
        let mut data = self.0.data.borrow_mut();
        if data.channels.len() == MAX_PROFILED_CHANNELS && !data.channels.contains_key(channel) {
            data.untracked_requests = data.untracked_requests.saturating_add(1);
            return None;
        }
        let stats = data.channels.entry(channel).or_default();
        stats.requests = stats.requests.saturating_add(1);
        stats.sent_bytes = stats.sent_bytes.saturating_add(size as u64);
        Some(mode)
    }

    fn finish(&self, channel: &'static str, mode: u64, reply_size: Result<usize, ()>) {
        if self.0.mode.get() != mode {
            return;
        }
        let mut data = self.0.data.borrow_mut();
        // If the caller has drained the interval, do not create an
        // orphaned response in the next one.
        let Some(stats) = data.channels.get_mut(channel) else {
            return;
        };
        match reply_size {
            Ok(size) => {
                stats.replies = stats.replies.saturating_add(1);
                stats.received_bytes = stats.received_bytes.saturating_add(size as u64);
            }
            Err(()) => stats.transport_errors = stats.transport_errors.saturating_add(1),
        }
    }
}

/// Wraps a real transport while preserving its method channels, reply bytes,
/// missing responses and transport errors.
pub struct ProfiledFlutterPlatformMessenger<M> {
    transport: M,
    profiler: PlatformChannelProfiler,
}

impl<M> ProfiledFlutterPlatformMessenger<M> {
    #[must_use]
    pub fn new(transport: M, profiler: PlatformChannelProfiler) -> Self {
        Self {
            transport,
            profiler,
        }
    }

    #[must_use]
    pub fn into_inner(self) -> M {
        self.transport
    }
}

impl<M: FlutterPlatformMessenger> FlutterPlatformMessenger for ProfiledFlutterPlatformMessenger<M> {
    type Error = M::Error;

    async fn send_platform_message(
        &mut self,
        channel: &'static str,
        payload: Option<Vec<u8>>,
    ) -> Result<Option<Vec<u8>>, Self::Error> {
        let profile = self
            .profiler
            .begin(channel, payload.as_ref().map_or(0, Vec::len));
        let reply = self.transport.send_platform_message(channel, payload).await;
        if let Some(mode) = profile {
            self.profiler.finish(
                channel,
                mode,
                reply
                    .as_ref()
                    .map(|bytes| bytes.as_ref().map_or(0, Vec::len))
                    .map_err(|_| ()),
            );
        }
        reply
    }
}
