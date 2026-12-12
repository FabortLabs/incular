//! Foundation background computations following Rust ownership rules.

use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
};

/// Whether the application was compiled for the WebAssembly web target.
pub const IS_WEB: bool = cfg!(all(target_arch = "wasm32", target_os = "unknown"));

/// An error from scheduling or running a background computation.
#[derive(Debug, thiserror::Error)]
pub enum ComputeError<E> {
    #[error("could not start the compute worker: {0}")]
    Spawn(String),
    #[error("the compute callback returned an error")]
    Callback(E),
    #[error("the compute worker panicked: {0}")]
    Panicked(String),
}

/// Options for a one-shot computation.
#[derive(Clone, Debug, Default)]
pub struct ComputeOptions {
    debug_label: Option<String>,
}

impl ComputeOptions {
    #[must_use]
    pub fn debug_label(mut self, label: impl Into<String>) -> Self {
        self.debug_label = Some(label.into());
        self
    }

    /// Runs a synchronous function off the caller's thread on native targets.
    /// In a browser, the callback starts on a later microtask on the current
    /// event loop; it does not run in a Web Worker.
    pub fn spawn<M, T, E>(
        self,
        message: M,
        work: impl FnOnce(M) -> Result<T, E> + Send + 'static,
    ) -> ComputeTask<T, E>
    where
        M: Send + 'static,
        T: Send + 'static,
        E: Send + 'static,
    {
        self.spawn_async(message, move |message| async move { work(message) })
    }

    /// Runs an async callback on its native worker or the browser's event loop,
    /// constructing the future there. Native platform executors are not inherited.
    pub fn spawn_async<M, T, E, F>(
        self,
        message: M,
        work: impl FnOnce(M) -> F + Send + 'static,
    ) -> ComputeTask<T, E>
    where
        M: Send + 'static,
        T: Send + 'static,
        E: Send + 'static,
        F: Future<Output = Result<T, E>> + 'static,
    {
        #[cfg(not(target_arch = "wasm32"))]
        return native::launch(self.debug_label, move || native::block_on(work(message)));

        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        {
            let (sender, receiver) = futures_channel::oneshot::channel();
            wasm_bindgen_futures::spawn_local(async move {
                let result = work(message).await.map_err(ComputeError::Callback);
                // The scheduled callback owns its work even if nobody needs the reply.
                let _ = sender.send(result);
            });
            ComputeTask { receiver }
        }

        #[cfg(all(target_arch = "wasm32", not(target_os = "unknown")))]
        {
            let _ = self;
            ComputeTask {
                local: Box::pin(async move { work(message).await.map_err(ComputeError::Callback) }),
            }
        }
    }
}

/// Schedules an owned computation with default options. Awaiting its
/// result does not block the caller. Dropping the result handle discards
/// the reply; it does not interrupt work scheduled on a native worker or
/// browser event loop.
///
/// Ownership makes unsupported transfers a compile-time error:
/// ```compile_fail
/// use std::rc::Rc;
/// let message = Rc::new(42);
/// let _ = incular_core::compute(message, |value| Ok::<_, ()>(*value));
/// ```
/// A non-transferable error cannot cross the worker boundary either:
/// ```compile_fail
/// use std::rc::Rc;
/// let _ = incular_core::compute(0, |_| Err::<u32, _>(Rc::new("not transferable")));
/// ```
/// A callback cannot capture a single-threaded value:
/// ```compile_fail
/// use std::rc::Rc;
/// let local = Rc::new(7);
/// let _ = incular_core::compute(0, move |msg| Ok::<_, ()>(msg + *local));
/// ```
/// The result must also be transferable:
/// ```compile_fail
/// use std::rc::Rc;
/// let _ = incular_core::compute(0, |msg| Ok::<_, ()>(Rc::new(msg)));
/// ```
pub fn compute<M, T, E>(
    message: M,
    work: impl FnOnce(M) -> Result<T, E> + Send + 'static,
) -> ComputeTask<T, E>
where
    M: Send + 'static,
    T: Send + 'static,
    E: Send + 'static,
{
    ComputeOptions::default().spawn(message, work)
}

/// The one-shot result of a computation. Native output and wakers are
/// released when no sender or receiver remains.
#[must_use = "await the task to retrieve the compute result"]
pub struct ComputeTask<T, E> {
    #[cfg(not(target_arch = "wasm32"))]
    state: std::sync::Arc<std::sync::Mutex<native::Completion<T, E>>>,
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    receiver: futures_channel::oneshot::Receiver<Result<T, ComputeError<E>>>,
    #[cfg(all(target_arch = "wasm32", not(target_os = "unknown")))]
    local: Pin<Box<dyn Future<Output = Result<T, ComputeError<E>>>>>,
}

impl<T, E> Future for ComputeTask<T, E> {
    type Output = Result<T, ComputeError<E>>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let latest = context.waker().clone();
            let stale = {
                let mut state = self
                    .state
                    .lock()
                    .expect("compute completion mutex poisoned");
                if let Some(result) = state.result.take() {
                    return Poll::Ready(result);
                }
                assert!(
                    !state.done,
                    "a compute result can only be polled to completion once"
                );
                state.waker.replace(latest)
            };
            drop(stale);
            Poll::Pending
        }
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        {
            Pin::new(&mut self.get_mut().receiver)
                .poll(context)
                .map(|result| {
                    result.unwrap_or_else(|_| {
                        Err(ComputeError::Panicked(
                            "browser compute callback ended without a result".into(),
                        ))
                    })
                })
        }
        #[cfg(all(target_arch = "wasm32", not(target_os = "unknown")))]
        self.get_mut().local.as_mut().poll(context)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl<T, E> Drop for ComputeTask<T, E> {
    fn drop(&mut self) {
        let (waker, result) = {
            let mut state = self
                .state
                .lock()
                .expect("compute completion mutex poisoned");
            state.cancelled = true;
            (state.waker.take(), state.result.take())
        };
        drop(waker);
        drop(result);
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use std::{
        panic::{AssertUnwindSafe, catch_unwind},
        sync::{Arc, Mutex},
        task::{Wake, Waker},
        thread,
    };

    pub(super) struct Completion<T, E> {
        pub(super) result: Option<Result<T, ComputeError<E>>>,
        pub(super) waker: Option<Waker>,
        pub(super) done: bool,
        pub(super) cancelled: bool,
    }

    pub(super) fn launch<T: Send + 'static, E: Send + 'static>(
        label: Option<String>,
        work: impl FnOnce() -> Result<T, E> + Send + 'static,
    ) -> ComputeTask<T, E> {
        let state = Arc::new(Mutex::new(Completion {
            result: None,
            waker: None,
            done: false,
            cancelled: false,
        }));
        let publish = |state: &Mutex<Completion<T, E>>, result| {
            let waker = {
                let mut state = state.lock().expect("compute completion mutex poisoned");
                if state.cancelled {
                    return;
                }
                state.result = Some(result);
                state.done = true;
                state.waker.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        };
        if label.as_deref().is_some_and(|label| label.contains('\0')) {
            publish(
                &state,
                Err(ComputeError::Spawn("debug label contains NUL".into())),
            );
            return ComputeTask { state };
        }
        let builder =
            thread::Builder::new().name(label.unwrap_or_else(|| "incular-compute".into()));
        let worker = state.clone();
        if let Err(error) = builder.spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(work)).map_or_else(
                |error| {
                    let description = error
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| error.downcast_ref::<&str>().map(|text| (*text).to_owned()))
                        .unwrap_or_else(|| "non-string panic payload".into());
                    Err(ComputeError::Panicked(description))
                },
                |outcome| outcome.map_err(ComputeError::Callback),
            );
            publish(&worker, result);
        }) {
            publish(&state, Err(ComputeError::Spawn(error.to_string())));
        }
        ComputeTask { state }
    }

    struct ThreadWake(thread::Thread);
    impl Wake for ThreadWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    pub(super) fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
        let mut context = Context::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(result) => return result,
                Poll::Pending => thread::park(),
            }
        }
    }
}
