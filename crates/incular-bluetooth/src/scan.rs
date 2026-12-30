//! The host's end of a scan.

use crate::{Advertisement, DeviceId, ScanFilter, events::EventSink};
use incular_platform::device::{DeviceError, DeviceEvents};
use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// Advertisements that wait for the app.
const QUEUE: usize = 256;

/// Devices whose data is kept to add to. Phones change their address every few
/// minutes, so a long scan would otherwise remember them without end.
const REMEMBERED: usize = 512;

type Stop = Box<dyn FnOnce() + Send>;

/// Where a host reports the devices of a scan, from any thread and as often as
/// it hears them. It adds up what comes in parts, applies the filter and leaves
/// out repetitions.
///
/// The scan ends for the app when the last clone is dropped.
#[derive(Clone)]
pub struct ScanSink(Arc<Scan>);

struct Scan {
    filter: ScanFilter,
    state: Mutex<State>,
}

struct State {
    /// `None` after the end.
    events: Option<EventSink<Advertisement>>,
    devices: HashMap<DeviceId, Heard>,
    /// Counts what was heard, as a clock.
    now: u64,
    stop: Option<Stop>,
}

struct Heard {
    advertisement: Advertisement,
    reported: bool,
    last: u64,
}

impl Scan {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The app stopped listening.
    fn stop(&self) {
        let (events, stop) = {
            let mut state = self.lock();
            state.devices = HashMap::new();
            (state.events.take(), state.stop.take())
        };
        drop(events);
        if let Some(stop) = stop {
            stop();
        }
    }
}

impl ScanSink {
    pub(crate) fn channel(filter: ScanFilter) -> (Self, DeviceEvents<Advertisement>) {
        let (sender, events) = DeviceEvents::channel(QUEUE);
        let scan = Arc::new(Scan {
            filter,
            state: Mutex::new(State {
                events: Some(EventSink::new(sender)),
                devices: HashMap::new(),
                now: 0,
                stop: None,
            }),
        });
        let stopped = Arc::downgrade(&scan);
        let events = events.on_stop(move || {
            if let Some(scan) = stopped.upgrade() {
                scan.stop();
            }
        });
        (Self(scan), events)
    }

    /// The app looks for these devices. A host may leave out others, but need
    /// not.
    #[must_use]
    pub fn filter(&self) -> &ScanFilter {
        &self.0.filter
    }

    /// Runs `stop` when the app stops listening, or now if it already has. The
    /// host turns the radio off in it.
    pub fn on_stop(&self, stop: impl FnOnce() + Send + 'static) {
        let mut state = self.0.lock();
        if state.events.is_some() {
            state.stop = Some(Box::new(stop));
        } else {
            drop(state);
            stop();
        }
    }

    /// Whether the scan has ended.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.0.lock().events.is_none()
    }

    /// Reports what was heard, which may be only a part of what the device
    /// says.
    pub fn found(&self, advertisement: Advertisement) {
        let (events, news) = {
            let mut state = self.0.lock();
            let state = &mut *state;
            let Some(events) = &state.events else {
                return;
            };
            state.now += 1;
            let heard = match state.devices.get_mut(&advertisement.id) {
                Some(heard) => {
                    if heard.advertisement.update(advertisement) {
                        heard.reported = false;
                    }
                    heard
                }
                None => {
                    if state.devices.len() >= REMEMBERED {
                        forget_older_half(&mut state.devices);
                    }
                    state
                        .devices
                        .entry(advertisement.id.clone())
                        .or_insert(Heard {
                            advertisement,
                            reported: false,
                            last: 0,
                        })
                }
            };
            heard.last = state.now;
            let filter = &self.0.filter;
            if heard.reported && !filter.every_advertisement
                || !filter.matches(&heard.advertisement)
            {
                return;
            }
            heard.reported = true;
            (events.clone(), heard.advertisement.clone())
        };
        // Not under the lock: it wakes the app, which may stop the scan.
        events.send(news);
    }

    /// Ends the scan with `error`.
    pub fn fail(&self, error: DeviceError) {
        let (events, stop) = {
            let mut state = self.0.lock();
            (state.events.take(), state.stop.take())
        };
        // `stop` was for an app that loses interest; the host knows already.
        drop(stop);
        if let Some(events) = events {
            events.fail(error);
        }
    }
}

/// All at once, so that a crowd does not cost a search for each device.
fn forget_older_half(devices: &mut HashMap<DeviceId, Heard>) {
    let mut times: Vec<_> = devices.values().map(|heard| heard.last).collect();
    let middle = times.len() / 2;
    let (_, middle, _) = times.select_nth_unstable(middle);
    let middle = *middle;
    devices.retain(|_, heard| heard.last >= middle);
}

impl fmt::Debug for ScanSink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("ScanSink")
            .field(&self.0.filter)
            .finish()
    }
}
