//! What an app asks of its host, and the way back.

use crate::{LocationOptions, Position};
use incular_platform::device::{DeviceError, DeviceEventSender, DeviceEvents};
use std::{
    fmt,
    sync::{Arc, Mutex, PoisonError},
};

/// What an application asks of the system, or of a [`fake`](crate::fake).
#[derive(Debug)]
#[non_exhaustive]
pub struct LocationRequest {
    pub options: LocationOptions,
    /// The app wants only the first position.
    pub once: bool,
    /// Where the positions go.
    pub positions: PositionSender,
}

impl LocationRequest {
    pub(crate) fn new(
        options: LocationOptions,
        once: bool,
        queue: usize,
    ) -> (Self, DeviceEvents<Position>) {
        let (events, positions) = DeviceEvents::channel(queue);
        let stop = Arc::new(Mutex::new(Stop::Listening(None)));
        let stopped = stop.clone();
        let request = Self {
            options,
            once,
            positions: PositionSender {
                events,
                stop,
                meters: options.meters(),
                last: Mutex::new(None),
            },
        };
        (request, positions.on_stop(move || Stop::set(&stopped)))
    }
}

type OnStop = Box<dyn FnOnce() + Send>;

enum Stop {
    Listening(Option<OnStop>),
    Stopped,
}

impl Stop {
    fn set(stop: &Mutex<Self>) {
        let before = std::mem::replace(
            &mut *stop.lock().unwrap_or_else(PoisonError::into_inner),
            Self::Stopped,
        );
        if let Self::Listening(Some(stop)) = before {
            stop();
        }
    }
}

/// Where a host sends positions, from any thread. Dropping it ends the app's
/// stream.
pub struct PositionSender {
    events: DeviceEventSender<Position>,
    stop: Arc<Mutex<Stop>>,
    meters: f64,
    last: Mutex<Option<Position>>,
}

impl PositionSender {
    /// Hands `position` to the app, unless it is too close to the one before;
    /// see [`LocationOptions::every_meters`].
    pub fn send(&self, position: Position) {
        if self.meters > 0.0 {
            let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
            if last.is_some_and(|last| last.distance_to(&position) < self.meters) {
                return;
            }
            *last = Some(position);
        }
        self.events.send(position);
    }

    /// Ends the app's stream with `error`.
    pub fn fail(self, error: DeviceError) {
        self.events.fail(error);
    }

    /// Runs `stop` once the app no longer listens, on the thread that stopped,
    /// or at once if that was before. It replaces an earlier one.
    pub fn on_stop(&self, stop: impl FnOnce() + Send + 'static) {
        let mut state = self.stop.lock().unwrap_or_else(PoisonError::into_inner);
        if let Stop::Listening(waiting) = &mut *state {
            *waiting = Some(Box::new(stop));
        } else {
            drop(state);
            stop();
        }
    }

    /// Whether the app no longer listens.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.events.is_abandoned()
    }
}

impl fmt::Debug for PositionSender {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PositionSender")
    }
}
