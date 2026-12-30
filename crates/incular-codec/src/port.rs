//! Between the system's codec, on threads of its own, and the stream that the
//! app reads.

use incular_platform::device::DeviceError;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Waker},
};

/// How many inputs may wait for the codec. Enough to keep it busy while the app
/// handles an output, and few enough for a camera to do without its frames.
const WAITING: usize = 3;

/// A running encoder or decoder of the system. It never blocks the caller for
/// long. Dropping it stops the work at once.
pub(crate) trait Engine<I>: Send {
    /// Takes an input. [`Outlet::taken`] says that it was used.
    fn push(&mut self, input: I);
    /// There is no more input. [`Outlet::finish`] follows the last output.
    fn finish(&mut self);
}

struct State<O> {
    outputs: VecDeque<O>,
    /// Inputs that the codec has not used yet.
    waiting: usize,
    /// How often the codec left something out, since the last look.
    lost: u64,
    end: Option<Result<(), DeviceError>>,
    is_abandoned: bool,
    waker: Option<Waker>,
}

/// Nothing panics under the lock.
fn lock<O>(state: &Mutex<State<O>>) -> MutexGuard<'_, State<O>> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The app's side.
pub(crate) struct Port<O>(Arc<Mutex<State<O>>>);

pub(crate) enum Progress<O> {
    Output(O),
    /// The codec has room for another input.
    Hungry,
    Busy,
    Ended(Result<(), DeviceError>),
}

impl<O> Port<O> {
    pub(crate) fn new() -> (Self, Outlet<O>) {
        let state = Arc::new(Mutex::new(State {
            outputs: VecDeque::new(),
            waiting: 0,
            lost: 0,
            end: None,
            is_abandoned: false,
            waker: None,
        }));
        (Self(state.clone()), Outlet(Arc::new(Sender(state))))
    }

    /// What to do next. Any later change wakes the task of `context`.
    pub(crate) fn poll(&self, context: &Context<'_>) -> Progress<O> {
        let mut state = lock(&self.0);
        if let Some(output) = state.outputs.pop_front() {
            return Progress::Output(output);
        }
        if let Some(end) = state.end.clone() {
            return Progress::Ended(end);
        }
        match &mut state.waker {
            Some(waker) => waker.clone_from(context.waker()),
            none => *none = Some(context.waker().clone()),
        }
        if state.waiting < WAITING {
            Progress::Hungry
        } else {
            Progress::Busy
        }
    }

    /// How often the codec left something out, since the last call.
    pub(crate) fn take_lost(&self) -> u64 {
        std::mem::take(&mut lock(&self.0).lost)
    }

    pub(crate) fn add_waiting(&self) {
        lock(&self.0).waiting += 1;
    }
}

impl<O> Drop for Port<O> {
    fn drop(&mut self) {
        let unread = {
            let mut state = lock(&self.0);
            state.is_abandoned = true;
            state.waker = None;
            std::mem::take(&mut state.outputs)
        };
        // Frames may call their codec when they go.
        drop(unread);
    }
}

/// The codec's side. When the last clone goes before [`Self::finish`] or
/// [`Self::fail`], the app gets [`DeviceError::Stopped`].
pub(crate) struct Outlet<O>(Arc<Sender<O>>);

struct Sender<O>(Arc<Mutex<State<O>>>);

impl<O> Clone for Outlet<O> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<O> Outlet<O> {
    pub(crate) fn send(&self, output: O) {
        let mut state = lock(&self.0.0);
        if state.is_abandoned || state.end.is_some() {
            drop(state);
            drop(output);
            return;
        }
        state.outputs.push_back(output);
        wake(state);
    }

    /// The codec has used an input, and let go of it.
    pub(crate) fn taken(&self) {
        let mut state = lock(&self.0.0);
        state.waiting = state.waiting.saturating_sub(1);
        wake(state);
    }

    /// The codec goes on, but without something that went in.
    #[allow(dead_code, reason = "most systems fail instead")]
    pub(crate) fn lose(&self) {
        lock(&self.0.0).lost += 1;
    }

    /// There are no more outputs.
    pub(crate) fn finish(&self) {
        self.0.end(Ok(()));
    }

    /// The codec broke down.
    pub(crate) fn fail(&self, error: DeviceError) {
        self.0.end(Err(error));
    }

    /// Whether nobody wants more outputs.
    #[allow(dead_code, reason = "not every system can stop halfway")]
    pub(crate) fn is_abandoned(&self) -> bool {
        lock(&self.0.0).is_abandoned
    }
}

impl<O> Sender<O> {
    /// Only the first call counts.
    fn end(&self, how: Result<(), DeviceError>) {
        let mut state = lock(&self.0);
        if state.end.is_none() {
            state.end = Some(how);
            wake(state);
        }
    }
}

impl<O> Drop for Sender<O> {
    fn drop(&mut self) {
        self.end(Err(DeviceError::Stopped));
    }
}

fn wake<O>(mut state: MutexGuard<'_, State<O>>) {
    let waker = state.waker.take();
    // The waker may poll at once.
    drop(state);
    if let Some(waker) = waker {
        waker.wake();
    }
}
