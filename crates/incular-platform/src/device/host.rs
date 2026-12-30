//! Who answers an API's calls: the shell the app runs in, or a test.

use super::{DeviceFuture, DeviceReply};
use std::{
    fmt,
    marker::PhantomData,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread::{self, ThreadId},
};

type Handler<R> = Arc<dyn Fn(R) + Send + Sync>;

struct State<R> {
    installed: Option<Handler<R>>,
    /// Requests from before the application ran.
    awaited: Vec<R>,
    /// The last one answers, in place of `installed`.
    fakes: Vec<(u64, Handler<R>)>,
    /// The thread that installed `fakes`.
    faker: Option<ThreadId>,
    next_fake: u64,
}

/// Takes the requests `R` of an API to the host that answers them. Each API
/// has one in a `static`.
///
/// Requests made before there is a host wait for it, so an app may use the API
/// from its first build on.
pub struct DeviceHost<R> {
    state: Mutex<State<R>>,
    /// The last fake was dropped.
    unfaked: Condvar,
}

impl<R> DeviceHost<R> {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: Mutex::new(State {
                installed: None,
                awaited: Vec::new(),
                fakes: Vec::new(),
                faker: None,
                next_fake: 0,
            }),
            unfaked: Condvar::new(),
        }
    }

    /// Installs `handler`, in place of any earlier one. It runs on the thread
    /// of each caller.
    pub fn install(&self, handler: impl Fn(R) + Send + Sync + 'static) {
        let handler: Handler<R> = Arc::new(handler);
        let awaited = {
            let mut state = self.lock();
            state.installed = Some(handler.clone());
            std::mem::take(&mut state.awaited)
        };
        awaited.into_iter().for_each(|request| handler(request));
    }

    /// Sends a request that needs no answer, or carries its own way to give
    /// one, such as a [`DeviceEventSender`](super::DeviceEventSender).
    pub fn send(&self, request: R) {
        let handler = {
            let mut state = self.lock();
            let fake = state.fakes.last().map(|(_, fake)| fake.clone());
            match fake.or_else(|| state.installed.clone()) {
                Some(handler) => handler,
                None => {
                    state.awaited.push(request);
                    return;
                }
            }
        };
        handler(request);
    }

    /// Sends the request that `request` makes around the way to answer it. A
    /// host that drops the request answers
    /// [`Stopped`](super::DeviceError::Stopped).
    pub fn ask<T>(&self, request: impl FnOnce(DeviceReply<T>) -> R) -> DeviceFuture<T> {
        let (reply, answer) = DeviceFuture::channel();
        self.send(request(reply));
        answer
    }

    /// Lets `handler` answer in place of the installed host until the result
    /// is dropped, for tests. A second fake from the same thread goes before
    /// the first.
    ///
    /// The host belongs to the whole process, so tests on other threads that
    /// fake the same API wait here for their turn. A test that uses the API
    /// without a fake is not held back.
    pub fn fake(&'static self, handler: impl Fn(R) + Send + Sync + 'static) -> FakeHost
    where
        R: Send,
    {
        let thread = thread::current().id();
        let mut state = self.lock();
        while state.faker.is_some_and(|faker| faker != thread) {
            state = self
                .unfaked
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        state.faker = Some(thread);
        let id = state.next_fake;
        state.next_fake += 1;
        state.fakes.push((id, Arc::new(handler)));
        FakeHost {
            host: self,
            id,
            _thread: PhantomData,
        }
    }

    /// Handlers never run under the lock.
    fn lock(&self) -> MutexGuard<'_, State<R>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<R> Default for DeviceHost<R> {
    fn default() -> Self {
        Self::new()
    }
}

impl<R> fmt::Debug for DeviceHost<R> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DeviceHost")
    }
}

trait Fakes: Sync {
    fn remove(&self, id: u64);
}

impl<R: Send> Fakes for DeviceHost<R> {
    fn remove(&self, id: u64) {
        let mut state = self.lock();
        let index = state.fakes.iter().position(|(fake, _)| *fake == id);
        let removed = index.map(|index| state.fakes.remove(index));
        if state.fakes.is_empty() {
            state.faker = None;
            self.unfaked.notify_all();
        }
        drop(state);
        // What the handler holds may use the host.
        drop(removed);
    }
}

/// Keeps a fake from [`DeviceHost::fake`] installed. It stays on the thread of
/// its test.
#[must_use = "dropping this removes the fake"]
pub struct FakeHost {
    host: &'static dyn Fakes,
    id: u64,
    _thread: PhantomData<*const ()>,
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        self.host.remove(self.id);
    }
}

impl fmt::Debug for FakeHost {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FakeHost")
    }
}
