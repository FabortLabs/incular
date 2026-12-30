//! What a device keeps reporting: a bounded queue from its host to the app.

use super::DeviceError;
use futures_core::{FusedStream, Stream};
use std::{
    collections::VecDeque,
    fmt,
    future::poll_fn,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
};

struct Queue<T> {
    items: VecDeque<T>,
    /// Never 0.
    capacity: usize,
    lost: u64,
    /// The error that ends the stream, after `items`.
    error: Option<DeviceError>,
    /// The sender is gone.
    ended: bool,
    /// The app stopped listening.
    abandoned: bool,
    waker: Option<Waker>,
}

/// Nothing panics under the lock.
fn lock<T>(queue: &Mutex<Queue<T>>) -> MutexGuard<'_, Queue<T>> {
    queue.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a device reports until this is dropped, which also stops the device.
///
/// ```
/// # async fn read(mut positions: incular_platform::device::DeviceEvents<u32>)
/// #     -> Result<(), incular_platform::device::DeviceError> {
/// while let Some(position) = positions.try_next().await? {
///     println!("{position}");
/// }
/// # Ok(())
/// # }
/// ```
///
/// It holds a fixed number of events. When the app falls behind, the oldest
/// make room, and [`lost`](Self::lost) counts them. As a [`Stream`] it yields
/// `Result`s; an error is always the last.
#[must_use = "dropping this stops the device"]
pub struct DeviceEvents<T> {
    queue: Arc<Mutex<Queue<T>>>,
    stop: Option<Box<dyn FnOnce() + Send>>,
}

impl<T> DeviceEvents<T> {
    /// The two ends of a queue of `capacity` events, at least one, for hosts.
    /// With a capacity of one the app always gets the newest, which suits
    /// frames.
    pub fn channel(capacity: usize) -> (DeviceEventSender<T>, Self) {
        let queue = Arc::new(Mutex::new(Queue {
            items: VecDeque::new(),
            capacity: capacity.max(1),
            lost: 0,
            error: None,
            ended: false,
            abandoned: false,
            waker: None,
        }));
        let events = Self {
            queue: queue.clone(),
            stop: None,
        };
        (DeviceEventSender(queue), events)
    }

    /// A stream that only reports `error`, for a device that did not start.
    pub fn failed(error: DeviceError) -> Self {
        let (sender, events) = Self::channel(1);
        sender.fail(error);
        events
    }

    /// Runs `stop` when the app drops this, on that thread. Hosts turn the
    /// device off in it. It replaces an earlier one.
    pub fn on_stop(mut self, stop: impl FnOnce() + Send + 'static) -> Self {
        self.stop = Some(Box::new(stop));
        self
    }

    /// Waits for the next event. `None` means that there are no more.
    ///
    /// # Errors
    ///
    /// Why the device stopped, once. `None` follows.
    pub async fn try_next(&mut self) -> Result<Option<T>, DeviceError> {
        poll_fn(|context| Pin::new(&mut *self).poll_next(context))
            .await
            .transpose()
    }

    /// How many events were dropped so far because the app read too slowly.
    #[must_use]
    pub fn lost(&self) -> u64 {
        lock(&self.queue).lost
    }
}

impl<T> Stream for DeviceEvents<T> {
    type Item = Result<T, DeviceError>;

    fn poll_next(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut queue = lock(&self.queue);
        if let Some(item) = queue.items.pop_front() {
            return Poll::Ready(Some(Ok(item)));
        }
        if queue.ended {
            return Poll::Ready(queue.error.take().map(Err));
        }
        match &mut queue.waker {
            Some(waker) => waker.clone_from(context.waker()),
            none => *none = Some(context.waker().clone()),
        }
        Poll::Pending
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let queue = lock(&self.queue);
        let ready = queue.items.len() + usize::from(queue.error.is_some());
        (ready, queue.ended.then_some(ready))
    }
}

impl<T> FusedStream for DeviceEvents<T> {
    fn is_terminated(&self) -> bool {
        self.size_hint() == (0, Some(0))
    }
}

impl<T> Drop for DeviceEvents<T> {
    fn drop(&mut self) {
        // The host may keep its end, and with it the queue, for longer.
        let unread = {
            let mut queue = lock(&self.queue);
            queue.abandoned = true;
            queue.waker = None;
            std::mem::take(&mut queue.items)
        };
        drop(unread);
        if let Some(stop) = self.stop.take() {
            stop();
        }
    }
}

impl<T> fmt::Debug for DeviceEvents<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DeviceEvents")
    }
}

/// Where a host sends events, from any thread. Dropping it ends the stream
/// after the events that wait in it.
pub struct DeviceEventSender<T>(Arc<Mutex<Queue<T>>>);

impl<T> DeviceEventSender<T> {
    /// Queues `event`, in place of the oldest when the queue is full. Never
    /// waits. Does nothing once the app stopped listening.
    pub fn send(&self, event: T) {
        let mut queue = lock(&self.0);
        if queue.abandoned {
            // `event` is dropped after the lock.
            drop(queue);
            return;
        }
        let oldest = if queue.items.len() == queue.capacity {
            queue.lost += 1;
            queue.items.pop_front()
        } else {
            None
        };
        queue.items.push_back(event);
        let waker = queue.waker.take();
        // Both may run code that uses the queue: the waker may poll at once,
        // and so may whatever a dropped frame calls.
        drop(queue);
        drop(oldest);
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Ends the stream with `error`.
    pub fn fail(self, error: DeviceError) {
        // The drop ends it.
        lock(&self.0).error = Some(error);
    }

    /// Whether the app stopped listening.
    #[must_use]
    pub fn is_abandoned(&self) -> bool {
        lock(&self.0).abandoned
    }
}

impl<T> Drop for DeviceEventSender<T> {
    fn drop(&mut self) {
        let waker = {
            let mut queue = lock(&self.0);
            queue.ended = true;
            queue.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl<T> fmt::Debug for DeviceEventSender<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DeviceEventSender")
    }
}

/// Sends the same events to everyone who listens, for hosts whose system
/// reports to the app as a whole: opened links, clipboard changes. It can be
/// a `static`.
pub struct DeviceEventHub<T>(Mutex<Hub<T>>);

struct Hub<T> {
    listeners: Vec<Arc<DeviceEventSender<T>>>,
    keeps: Keeps,
    /// What `keeps` says to keep, oldest first.
    kept: VecDeque<T>,
}

#[derive(Clone, Copy)]
enum Keeps {
    Nothing,
    /// At most this many, for everyone who listens later.
    Last(usize),
    /// At most this many, for the next to listen.
    Unheard(usize),
}

impl<T: Clone> DeviceEventHub<T> {
    #[must_use]
    pub const fn new() -> Self {
        Self::with(Keeps::Nothing)
    }

    /// A hub that sends the newest `capacity` events again to everyone who
    /// listens later. The intent that starts the app comes before the app can
    /// listen, and several plugins may wait for theirs.
    #[must_use]
    pub const fn keeping_last(capacity: usize) -> Self {
        Self::with(Keeps::Last(capacity))
    }

    /// A hub whose events wait while nobody listens, the newest `capacity` of
    /// them. Whoever listens next gets them, and nobody after: a page that is
    /// opened again must not follow an old link again.
    #[must_use]
    pub const fn keeping_unheard(capacity: usize) -> Self {
        Self::with(Keeps::Unheard(capacity))
    }

    const fn with(keeps: Keeps) -> Self {
        Self(Mutex::new(Hub {
            listeners: Vec::new(),
            keeps,
            kept: VecDeque::new(),
        }))
    }

    /// Listens from now on, with a queue of `capacity` events.
    pub fn subscribe(&self, capacity: usize) -> DeviceEvents<T> {
        let (sender, events) = DeviceEvents::channel(capacity);
        self.add(sender);
        events
    }

    /// Sends the events from now on to `sender` too, for hosts that a request
    /// brings one.
    pub fn add(&self, sender: DeviceEventSender<T>) {
        let mut hub = self.lock();
        match hub.keeps {
            Keeps::Unheard(_) => hub.kept.drain(..).for_each(|event| sender.send(event)),
            Keeps::Last(_) | Keeps::Nothing => {
                hub.kept.iter().for_each(|event| sender.send(event.clone()));
            }
        }
        hub.listeners.retain(|listener| !listener.is_abandoned());
        hub.listeners.push(Arc::new(sender));
    }

    /// Sends `event` to all listeners.
    pub fn send(&self, event: &T) {
        let listeners = {
            let mut hub = self.lock();
            hub.listeners.retain(|listener| !listener.is_abandoned());
            let capacity = match hub.keeps {
                Keeps::Last(capacity) => capacity,
                Keeps::Unheard(capacity) if hub.listeners.is_empty() => capacity,
                _ => 0,
            };
            if capacity > 0 {
                if hub.kept.len() == capacity {
                    hub.kept.pop_front();
                }
                hub.kept.push_back(event.clone());
            }
            hub.listeners.clone()
        };
        // Not under the lock: a listener that is woken may subscribe again.
        for listener in listeners {
            listener.send(event.clone());
        }
    }

    fn lock(&self) -> MutexGuard<'_, Hub<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T: Clone> Default for DeviceEventHub<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> fmt::Debug for DeviceEventHub<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DeviceEventHub")
    }
}
