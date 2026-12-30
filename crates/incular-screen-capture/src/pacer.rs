//! Keeps to the frame rate that the app wants, on systems that send every
//! frame they draw.

use crate::output::Output;
use incular_platform::device::spawn;
use incular_video::VideoFrame;
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// Hands frames on, at most one in each interval. The last of a movement waits
/// for its turn and is not lost, or the picture would stay behind the screen.
#[derive(Clone)]
pub(crate) struct Pacer(Arc<Shared>);

struct Shared {
    output: Output,
    interval: Duration,
    state: Mutex<State>,
}

struct State {
    /// When the next frame may go.
    next: Option<Instant>,
    waiting: Option<VideoFrame>,
    /// A task sends `waiting` at `next`.
    is_armed: bool,
}

impl Pacer {
    pub(crate) fn new(output: Output, interval: Duration) -> Self {
        Self(Arc::new(Shared {
            output,
            interval,
            state: Mutex::new(State {
                next: None,
                waiting: None,
                is_armed: false,
            }),
        }))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn show(&self, frame: VideoFrame) {
        let now = Instant::now();
        // A system that keeps to the rate by itself is never quite on time.
        let slack = self.0.interval / 4;
        let mut state = self.lock();
        let early = state.next.filter(|next| *next > now + slack);
        // A task that is late sends this in place of the older one.
        if early.is_none() && !state.is_armed {
            let due = state.next.unwrap_or(now).max(now);
            state.next = Some(due + self.0.interval);
            drop(state);
            self.0.output.show(frame);
            return;
        }
        let overtaken = state.waiting.replace(frame);
        let task = early.filter(|_| !std::mem::replace(&mut state.is_armed, true));
        drop(state);
        // Not under the lock: it may call into its producer.
        drop(overtaken);
        if let Some(due) = task {
            self.send_at(due);
        }
    }

    fn send_at(&self, due: Instant) {
        let this = self.clone();
        // The future only says when the work ended.
        drop(spawn(async move {
            tokio::time::sleep_until(due.into()).await;
            let waiting = {
                let mut state = this.lock();
                state.is_armed = false;
                state.next = Some(due.max(Instant::now()) + this.0.interval);
                state.waiting.take()
            };
            if let Some(frame) = waiting {
                this.0.output.show(frame);
            }
            Ok(())
        }));
    }
}
