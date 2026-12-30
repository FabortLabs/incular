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
        let mut state = self.lock();
        let Some(next) = state.next.filter(|next| *next > now) else {
            if state.is_armed {
                // The task is late, and sends this in place of the older one.
                let overtaken = state.waiting.replace(frame);
                drop(state);
                drop(overtaken);
                return;
            }
            state.next = Some(now + self.0.interval);
            drop(state);
            self.0.output.show(frame);
            return;
        };
        let overtaken = state.waiting.replace(frame);
        let was_armed = std::mem::replace(&mut state.is_armed, true);
        drop(state);
        drop(overtaken);
        if was_armed {
            return;
        }
        let this = self.clone();
        // The future only says when the work ended.
        drop(spawn(async move {
            tokio::time::sleep_until(next.into()).await;
            let waiting = {
                let mut state = this.lock();
                state.is_armed = false;
                state.next = Some(Instant::now() + this.0.interval);
                state.waiting.take()
            };
            if let Some(frame) = waiting {
                this.0.output.show(frame);
            }
            Ok(())
        }));
    }
}
