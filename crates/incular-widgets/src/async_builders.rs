//! Flutter's `FutureBuilder`, `StreamBuilder` and `StreamBuilderBase`
//! (`widgets/async.dart`).
//!
//! Widgets own no executor, so the asynchronous sources are UI-thread values
//! in the style of Dart's: a [`UiFuture`] completed through its
//! [`UiCompleter`], and a [`UiStream`] fed by its [`UiStreamController`].
//! Work running elsewhere completes them from a UI-thread callback, such as
//! the runtime's `spawn_into` completion. A builder that reads a source
//! tracks it, so a completion or event rebuilds it on the next frame.

use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::{Rc, Weak},
};

use incular_core::reactivity::DependencySource;

use crate::tree::RetainedState;
use crate::{BuildContext, Widget};

/// Flutter's `ConnectionState`: the state of a connection to an
/// asynchronous computation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnectionState {
    /// Not connected, such as a builder with no future or stream.
    None,
    /// Connected and waiting for the first result.
    Waiting,
    /// A stream that has delivered at least one event and is still open.
    Active,
    /// The computation finished.
    Done,
}

/// Flutter's `AsyncSnapshot`: the latest interaction with a future or
/// stream. A reconnection changes the connection state while
/// [`AsyncSnapshot::in_state`] keeps the previous data or error.
#[derive(Clone, Debug, PartialEq)]
pub struct AsyncSnapshot<T, E> {
    pub connection_state: ConnectionState,
    pub data: Option<T>,
    pub error: Option<E>,
    stack_trace: Option<Rc<str>>,
}

/// Why a snapshot cannot supply data. A computation failure retains the
/// original error and its trace; a snapshot that has not produced any data
/// is a separate case.
#[derive(Debug, PartialEq, Eq)]
pub enum AsyncSnapshotDataError<'a, E> {
    Failed { error: &'a E, stack_trace: &'a str },
    MissingData,
}

impl<T, E> AsyncSnapshot<T, E> {
    /// `AsyncSnapshot.nothing()`: no connection, data or error.
    #[must_use]
    pub const fn nothing() -> Self {
        Self {
            connection_state: ConnectionState::None,
            data: None,
            error: None,
            stack_trace: None,
        }
    }

    /// `AsyncSnapshot.waiting()`.
    #[must_use]
    pub const fn waiting() -> Self {
        Self {
            connection_state: ConnectionState::Waiting,
            data: None,
            error: None,
            stack_trace: None,
        }
    }

    #[must_use]
    pub const fn with_data(connection_state: ConnectionState, data: T) -> Self {
        Self {
            connection_state,
            data: Some(data),
            error: None,
            stack_trace: None,
        }
    }

    #[must_use]
    pub const fn with_error(connection_state: ConnectionState, error: E) -> Self {
        Self {
            connection_state,
            data: None,
            error: Some(error),
            stack_trace: None,
        }
    }

    /// Records the caller's stack trace without replacing the typed error.
    #[must_use]
    pub fn with_error_and_stack_trace(
        connection_state: ConnectionState,
        error: E,
        stack_trace: impl Into<Rc<str>>,
    ) -> Self {
        Self {
            stack_trace: Some(stack_trace.into()),
            ..Self::with_error(connection_state, error)
        }
    }

    /// No trace for a data or empty snapshot; errors without a supplied
    /// trace have an empty trace, like Flutter's `StackTrace.empty`.
    #[must_use]
    pub fn stack_trace(&self) -> Option<&str> {
        self.error
            .as_ref()
            .map(|_| self.stack_trace.as_deref().unwrap_or_default())
    }

    /// Returns the present data, or reports the original failure and trace
    /// without replacing either with the caller's stack.
    pub fn require_data(&self) -> Result<&T, AsyncSnapshotDataError<'_, E>> {
        if let Some(data) = &self.data {
            return Ok(data);
        }
        match &self.error {
            Some(error) => Err(AsyncSnapshotDataError::Failed {
                error,
                stack_trace: self.stack_trace.as_deref().unwrap_or_default(),
            }),
            None => Err(AsyncSnapshotDataError::MissingData),
        }
    }

    /// The same data or error in another connection state.
    #[must_use]
    pub fn in_state(self, connection_state: ConnectionState) -> Self {
        Self {
            connection_state,
            ..self
        }
    }

    #[must_use]
    pub const fn has_data(&self) -> bool {
        self.data.is_some()
    }

    #[must_use]
    pub const fn has_error(&self) -> bool {
        self.error.is_some()
    }
}

type FutureCallback<T, E> = Box<dyn FnOnce(FutureCompletion<T, E>)>;

#[derive(Clone)]
struct FutureCompletion<T, E> {
    outcome: Result<T, E>,
    stack_trace: Option<Rc<str>>,
}

struct FutureCell<T, E> {
    completion: RefCell<Option<FutureCompletion<T, E>>>,
    changes: DependencySource,
    callbacks: RefCell<Vec<(u64, FutureCallback<T, E>)>>,
}

pub(crate) struct UiFutureSubscription<T, E> {
    cell: Weak<FutureCell<T, E>>,
    id: u64,
}

impl<T, E> Drop for UiFutureSubscription<T, E> {
    fn drop(&mut self) {
        if let Some(cell) = self.cell.upgrade() {
            let callback = {
                let mut entries = cell.callbacks.borrow_mut();
                entries
                    .iter()
                    .position(|(id, _)| *id == self.id)
                    .map(|slot| entries.remove(slot))
            };
            drop(callback);
        }
    }
}

/// A value that becomes available later on the UI thread, like Dart's
/// `Future`. Clones share one completion; two futures are the same future
/// only when one was cloned from the other.
pub struct UiFuture<T, E> {
    cell: Rc<FutureCell<T, E>>,
}

impl<T, E> Clone for UiFuture<T, E> {
    fn clone(&self) -> Self {
        Self {
            cell: self.cell.clone(),
        }
    }
}

impl<T, E> PartialEq for UiFuture<T, E> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.cell, &other.cell)
    }
}

impl<T, E> fmt::Debug for UiFuture<T, E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UiFuture")
            .field("completed", &self.cell.completion.borrow().is_some())
            .finish()
    }
}

impl<T: Clone, E: Clone> UiFuture<T, E> {
    /// A pending future and the completer that finishes it.
    #[must_use]
    pub fn pending() -> (Self, UiCompleter<T, E>) {
        let future = Self {
            cell: Rc::new(FutureCell {
                completion: RefCell::new(None),
                changes: DependencySource::default(),
                callbacks: RefCell::default(),
            }),
        };
        let completer = UiCompleter {
            future: future.clone(),
        };
        (future, completer)
    }

    /// A future that already completed with `value`.
    #[must_use]
    pub fn value(value: T) -> Self {
        let (future, completer) = Self::pending();
        completer.complete(value);
        future
    }

    /// A future that already completed with `error`.
    #[must_use]
    pub fn error(error: E) -> Self {
        let (future, completer) = Self::pending();
        completer.complete_error(error);
        future
    }

    /// An already-failed future carrying the original trace.
    #[must_use]
    pub fn error_with_stack_trace(error: E, stack_trace: impl Into<Rc<str>>) -> Self {
        let (future, completer) = Self::pending();
        completer.complete_error_with_stack_trace(error, stack_trace);
        future
    }

    /// The outcome, if the future completed. Reading it inside a build
    /// makes that build depend on the completion.
    #[must_use]
    pub fn outcome(&self) -> Option<Result<T, E>> {
        self.cell.changes.track();
        self.cell
            .completion
            .borrow()
            .as_ref()
            .map(|completion| completion.outcome.clone())
    }

    fn completion(&self) -> Option<FutureCompletion<T, E>> {
        self.cell.changes.track();
        self.cell.completion.borrow().clone()
    }

    /// UI-thread completion for mounted effects that must not run in build.
    /// The returned lease cancels a still-pending callback on drop.
    pub(crate) fn listen_once(
        &self,
        callback: impl FnOnce(Result<T, E>) + 'static,
    ) -> Option<UiFutureSubscription<T, E>> {
        self.listen_once_completion(move |completion| callback(completion.outcome))
    }

    fn listen_once_completion(
        &self,
        callback: impl FnOnce(FutureCompletion<T, E>) + 'static,
    ) -> Option<UiFutureSubscription<T, E>> {
        let existing = self.cell.completion.borrow().clone();
        if let Some(outcome) = existing {
            callback(outcome);
            return None;
        }
        static NEXT_SUBSCRIPTION: incular_core::IdGenerator = incular_core::IdGenerator::new();
        let id = NEXT_SUBSCRIPTION.next();
        self.cell
            .callbacks
            .borrow_mut()
            .push((id, Box::new(callback)));
        Some(UiFutureSubscription {
            cell: Rc::downgrade(&self.cell),
            id,
        })
    }

    #[must_use]
    pub fn is_completed(&self) -> bool {
        self.cell.completion.borrow().is_some()
    }

    /// Delivers this future's value or traced error, then Done, through a
    /// new single-subscription stream. Completion before the first
    /// subscription is held until that listener arrives.
    #[must_use]
    pub fn as_stream(&self) -> UiStream<T, E>
    where
        T: 'static,
        E: 'static,
    {
        let stream = UiStream {
            cell: Rc::new(StreamCell {
                listeners: RefCell::new(Vec::new()),
                closed: Cell::new(false),
                dispatching: Cell::new(false),
                from_future: Some(FutureStream {
                    source: RefCell::new(Some(self.clone())),
                    forwarding: RefCell::new(None),
                    listened: Cell::new(false),
                    buffered: RefCell::new(None),
                }),
            }),
        };
        let weak = Rc::downgrade(&stream.cell);
        let forwarding = self.listen_once_completion(move |completion| {
            let Some(cell) = weak.upgrade() else {
                return;
            };
            let event = match (completion.outcome, completion.stack_trace) {
                (Ok(data), _) => StreamEvent::Data(data),
                (Err(error), None) => StreamEvent::Error(error),
                (Err(error), Some(stack_trace)) => {
                    StreamEvent::ErrorWithStackTrace { error, stack_trace }
                }
            };
            let source = cell.from_future.as_ref().expect("future-backed stream");
            let controller = UiStreamController {
                stream: UiStream { cell: cell.clone() },
            };
            if source.listened.get() {
                controller.dispatch(&event);
            } else {
                *source.buffered.borrow_mut() = Some(event);
            }
            controller.close();
            source.forwarding.take();
            source.source.take();
        });
        *stream
            .cell
            .from_future
            .as_ref()
            .unwrap()
            .forwarding
            .borrow_mut() = forwarding;
        stream
    }
}

/// Completes a [`UiFuture`], like Dart's `Completer`. A future completes
/// once; later completions are ignored.
pub struct UiCompleter<T, E> {
    future: UiFuture<T, E>,
}

impl<T: Clone, E: Clone> UiCompleter<T, E> {
    #[must_use]
    pub fn future(&self) -> UiFuture<T, E> {
        self.future.clone()
    }

    /// Returns false when the future had already completed.
    pub fn complete(&self, value: T) -> bool {
        self.finish(Ok(value), None)
    }

    /// Returns false when the future had already completed.
    pub fn complete_error(&self, error: E) -> bool {
        self.finish(Err(error), None)
    }

    /// Completes once with the original error and trace; a second completion
    /// does not replace either.
    pub fn complete_error_with_stack_trace(
        &self,
        error: E,
        stack_trace: impl Into<Rc<str>>,
    ) -> bool {
        self.finish(Err(error), Some(stack_trace.into()))
    }

    fn finish(&self, outcome: Result<T, E>, stack_trace: Option<Rc<str>>) -> bool {
        let cell = &self.future.cell;
        if cell.completion.borrow().is_some() {
            return false;
        }
        let callbacks = cell.callbacks.take();
        let completion = FutureCompletion {
            outcome,
            stack_trace,
        };
        let value = (!callbacks.is_empty()).then(|| completion.clone());
        *cell.completion.borrow_mut() = Some(completion);
        cell.changes.notify();
        if let Some(value) = value {
            for (_, callback) in callbacks {
                callback(value.clone());
            }
        }
        true
    }
}

/// Flutter's `FutureBuilder`: builds from the latest snapshot of `future`.
///
/// As in Flutter, the snapshot is waiting until the future completes, then
/// done with its data or error. Replacing the future reconnects, keeping the
/// previous data or error in the waiting snapshot. A future that already
/// completed shows its result on the first build, as Flutter does for a
/// `SynchronousFuture`.
pub struct FutureBuilder<T, E> {
    future: Option<UiFuture<T, E>>,
    initial_data: Option<T>,
    builder: AsyncWidgetBuilder<T, E>,
    #[cfg(debug_assertions)]
    debug_error: Option<Rc<FutureErrorObserver<E>>>,
}

#[cfg(debug_assertions)]
type FutureErrorObserver<E> = dyn Fn(&E, &str);

/// Builds a widget from the latest [`AsyncSnapshot`].
pub type AsyncWidgetBuilder<T, E> =
    Rc<dyn for<'a> Fn(&BuildContext<'a>, &AsyncSnapshot<T, E>) -> Widget>;

impl<T: Clone + 'static, E: Clone + 'static> FutureBuilder<T, E> {
    #[must_use]
    pub fn new<W: Into<Widget>>(
        future: Option<UiFuture<T, E>>,
        builder: impl for<'a> Fn(&BuildContext<'a>, &AsyncSnapshot<T, E>) -> W + 'static,
    ) -> Self {
        Self {
            future,
            initial_data: None,
            #[cfg(debug_assertions)]
            debug_error: None,
            builder: Rc::new(move |context, snapshot| builder(context, snapshot).into()),
        }
    }

    /// In debug builds, observes the original error and trace from the
    /// current future without consuming its error snapshot.
    ///
    /// Pending futures report at completion; completed futures report on
    /// attachment. Replacing the future or unmounting cancels a pending
    /// observation. This is a typed per-builder hook, unlike Flutter's
    /// global rethrow switch. Release builds ignore the observer.
    #[must_use]
    pub fn on_debug_error(self, observer: impl Fn(&E, &str) + 'static) -> Self {
        #[cfg(debug_assertions)]
        {
            Self {
                debug_error: Some(Rc::new(observer)),
                ..self
            }
        }
        #[cfg(not(debug_assertions))]
        {
            drop(observer);
            self
        }
    }

    /// The data of the first snapshot, before the future completes.
    #[must_use]
    pub fn initial_data(mut self, data: T) -> Self {
        self.initial_data = Some(data);
        self
    }
}

struct FutureBuilderState<T, E> {
    /// The future the snapshot follows, Flutter's `_activeCallbackIdentity`.
    future: RefCell<Option<UiFuture<T, E>>>,
    snapshot: RefCell<Option<Rc<AsyncSnapshot<T, E>>>>,
    #[cfg(debug_assertions)]
    debug_binding: RefCell<Option<DebugFutureBinding<T, E>>>,
}

#[cfg(debug_assertions)]
struct DebugFutureBinding<T, E> {
    future: UiFuture<T, E>,
    observer: Rc<RefCell<Rc<FutureErrorObserver<E>>>>,
    subscription: Option<UiFutureSubscription<T, E>>,
}

impl<T: 'static, E: 'static> RetainedState for FutureBuilderState<T, E> {
    #[cfg(debug_assertions)]
    const DISPOSE_ON_UNMOUNT: bool = true;

    #[cfg(debug_assertions)]
    fn dispose(&self) {
        let binding = self.debug_binding.borrow_mut().take();
        drop(binding);
    }

    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

impl<T: Clone + 'static, E: Clone + 'static> FutureBuilderState<T, E> {
    #[cfg(debug_assertions)]
    fn bind_debug_error(&self, config: &FutureBuilder<T, E>) {
        use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};
        use std::panic::{AssertUnwindSafe, catch_unwind};

        let (Some(future), Some(observer)) = (&config.future, &config.debug_error) else {
            self.dispose();
            return;
        };
        let existing = self
            .debug_binding
            .borrow()
            .as_ref()
            .filter(|binding| &binding.future == future)
            .map(|binding| binding.observer.clone());
        if let Some(existing) = existing {
            let previous = existing.replace(observer.clone());
            drop(previous);
            return;
        }

        let observer = Rc::new(RefCell::new(observer.clone()));
        let weak = Rc::downgrade(&observer);
        let previous = self.debug_binding.borrow_mut().replace(DebugFutureBinding {
            future: future.clone(),
            observer,
            subscription: None,
        });
        drop(previous);
        let observed = weak.clone();
        let subscription = future.listen_once_completion(move |completion| {
            // A different completion listener can remove this observer even
            // after the future takes ownership of the dispatch list.
            let (Err(error), Some(observer)) = (completion.outcome, weak.upgrade()) else {
                return;
            };
            let callback = observer.borrow().clone();
            drop(observer);
            let trace = completion.stack_trace.as_deref().unwrap_or_default();
            if let Err(payload) = catch_unwind(AssertUnwindSafe(|| callback(&error, trace))) {
                let message = payload
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                    .unwrap_or("FutureBuilder debug error observer panicked");
                FlutterError::report_error(
                    &FlutterErrorDetails::new(message)
                        .library("widgets library")
                        .context(ErrorDescription::new(
                            "while dispatching a FutureBuilder debug error",
                        )),
                );
            }
        });
        if let Some(binding) = self.debug_binding.borrow_mut().as_mut()
            && observed.as_ptr() == Rc::as_ptr(&binding.observer)
        {
            binding.subscription = subscription;
        }
    }

    fn snapshot(&self, config: &FutureBuilder<T, E>) -> Rc<AsyncSnapshot<T, E>> {
        let mut snapshot = self.snapshot.borrow_mut();
        let current = snapshot.take().map_or_else(
            || {
                // `initState`.
                config
                    .initial_data
                    .clone()
                    .map_or_else(AsyncSnapshot::nothing, |data| {
                        AsyncSnapshot::with_data(ConnectionState::None, data)
                    })
            },
            Rc::unwrap_or_clone,
        );
        let mut followed = self.future.borrow_mut();
        let mut current = if *followed == config.future {
            current
        } else {
            // `didUpdateWidget` with a new future: `_unsubscribe` and
            // `_subscribe`.
            let current = if followed.is_some() {
                current.in_state(ConnectionState::None)
            } else {
                current
            };
            followed.clone_from(&config.future);
            match &config.future {
                Some(_) if current.connection_state != ConnectionState::Done => {
                    current.in_state(ConnectionState::Waiting)
                }
                _ => current,
            }
        };
        if let Some(future) = &config.future
            && current.connection_state == ConnectionState::Waiting
        {
            match future.completion() {
                Some(FutureCompletion {
                    outcome: Ok(data), ..
                }) => {
                    current = AsyncSnapshot::with_data(ConnectionState::Done, data);
                }
                Some(FutureCompletion {
                    outcome: Err(error),
                    stack_trace,
                }) => {
                    current = AsyncSnapshot {
                        stack_trace,
                        ..AsyncSnapshot::with_error(ConnectionState::Done, error)
                    };
                }
                None => {}
            }
        }
        let current = Rc::new(current);
        *snapshot = Some(Rc::clone(&current));
        current
    }
}

impl<T: Clone + 'static, E: Clone + 'static> From<FutureBuilder<T, E>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: FutureBuilder<T, E>) -> Self {
        let config = Rc::new(value);
        Widget::mount_scoped_builder(
            |_| FutureBuilderState::<T, E> {
                future: RefCell::new(None),
                snapshot: RefCell::new(None),
                #[cfg(debug_assertions)]
                debug_binding: RefCell::new(None),
            },
            move |state, context| {
                let snapshot = state.snapshot(&config);
                #[cfg(debug_assertions)]
                state.bind_debug_error(&config);
                (config.builder)(context, &snapshot)
            },
        )
    }
}

/// One stream event, as Dart's `StreamSubscription` callbacks see it.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamEvent<T, E> {
    Data(T),
    Error(E),
    ErrorWithStackTrace { error: E, stack_trace: Rc<str> },
    Done,
}

type StreamCallback<T, E> = Box<dyn Fn(&StreamEvent<T, E>)>;

struct StreamListener<T, E> {
    active: Cell<bool>,
    callback: StreamCallback<T, E>,
}

struct StreamCell<T, E> {
    listeners: RefCell<Vec<Weak<StreamListener<T, E>>>>,
    closed: Cell<bool>,
    dispatching: Cell<bool>,
    from_future: Option<FutureStream<T, E>>,
}

struct FutureStream<T, E> {
    source: RefCell<Option<UiFuture<T, E>>>,
    forwarding: RefCell<Option<UiFutureSubscription<T, E>>>,
    listened: Cell<bool>,
    buffered: RefCell<Option<StreamEvent<T, E>>>,
}

/// A sequence of UI-thread events. A controller's stream broadcasts to
/// active listeners; a stream obtained from a future permits one listener.
pub struct UiStream<T, E> {
    cell: Rc<StreamCell<T, E>>,
}

impl<T, E> Clone for UiStream<T, E> {
    fn clone(&self) -> Self {
        Self {
            cell: self.cell.clone(),
        }
    }
}

impl<T, E> PartialEq for UiStream<T, E> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.cell, &other.cell)
    }
}

impl<T, E> fmt::Debug for UiStream<T, E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UiStream")
            .field("closed", &self.cell.closed.get())
            .finish()
    }
}

/// Keeps a [`UiStream`] listener registered until dropped, Dart's
/// `StreamSubscription.cancel` on drop.
#[must_use = "dropping the subscription stops listening"]
pub struct UiStreamSubscription<T, E> {
    listener: Rc<StreamListener<T, E>>,
    // The forwarder is weak and the cell only holds weak listeners, so
    // retaining the source while subscribed does not create a cycle.
    _future_stream: Option<Rc<StreamCell<T, E>>>,
}

/// Returned when listening twice to the same single-subscription stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a future-backed stream permits only one subscription")]
pub struct StreamAlreadyListened;

impl<T, E> Drop for UiStreamSubscription<T, E> {
    fn drop(&mut self) {
        self.listener.active.set(false);
    }
}

impl<T, E> UiStream<T, E> {
    /// Listens until the subscription is dropped. A closed stream delivers
    /// [`StreamEvent::Done`] at once, after any buffered future result.
    ///
    /// # Panics
    /// Panics on a second subscription to a future-backed stream. Use
    /// [`Self::try_listen`] to handle that mistake explicitly.
    pub fn listen(
        &self,
        listener: impl Fn(&StreamEvent<T, E>) + 'static,
    ) -> UiStreamSubscription<T, E> {
        self.try_listen(listener)
            .expect("a future-backed stream can be subscribed to once")
    }

    /// Listens, checking the single-subscription contract for future streams.
    pub fn try_listen(
        &self,
        listener: impl Fn(&StreamEvent<T, E>) + 'static,
    ) -> Result<UiStreamSubscription<T, E>, StreamAlreadyListened> {
        let buffered = match &self.cell.from_future {
            Some(source) if source.listened.replace(true) => return Err(StreamAlreadyListened),
            Some(source) => source.buffered.borrow_mut().take(),
            None => None,
        };
        let listener = Rc::new(StreamListener {
            active: Cell::new(true),
            callback: Box::new(listener),
        });
        if self.cell.closed.get() {
            if let Some(event) = buffered {
                (listener.callback)(&event);
            }
            (listener.callback)(&StreamEvent::Done);
        } else {
            self.cell
                .listeners
                .borrow_mut()
                .push(Rc::downgrade(&listener));
        }
        Ok(UiStreamSubscription {
            listener,
            _future_stream: self.cell.from_future.as_ref().map(|_| self.cell.clone()),
        })
    }

    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.cell.closed.get()
    }
}

/// Adds events synchronously to a broadcast [`UiStream`]. A reentrant
/// send on this controller or a send after close is ignored: it cannot
/// overtake the event being delivered or appear after Done.
pub struct UiStreamController<T, E> {
    stream: UiStream<T, E>,
}

impl<T, E> Default for UiStreamController<T, E> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, E> UiStreamController<T, E> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            stream: UiStream {
                cell: Rc::new(StreamCell {
                    listeners: RefCell::new(Vec::new()),
                    closed: Cell::new(false),
                    dispatching: Cell::new(false),
                    from_future: None,
                }),
            },
        }
    }

    #[must_use]
    pub fn stream(&self) -> UiStream<T, E> {
        self.stream.clone()
    }

    pub fn add(&self, data: T) {
        self.dispatch(&StreamEvent::Data(data));
    }

    pub fn add_error(&self, error: E) {
        self.dispatch(&StreamEvent::Error(error));
    }

    /// Delivers an error with its original trace to listeners and builders.
    pub fn add_error_with_stack_trace(&self, error: E, stack_trace: impl Into<Rc<str>>) {
        self.dispatch(&StreamEvent::ErrorWithStackTrace {
            error,
            stack_trace: stack_trace.into(),
        });
    }

    /// Delivers [`StreamEvent::Done`] and drops every listener. Later events
    /// are ignored.
    pub fn close(&self) {
        let cell = &self.stream.cell;
        if cell.dispatching.get() || cell.closed.replace(true) {
            return;
        }
        self.dispatch_event(&StreamEvent::Done);
    }

    fn dispatch(&self, event: &StreamEvent<T, E>) {
        if self.stream.cell.closed.get() {
            return;
        }
        self.dispatch_event(event);
    }

    fn dispatch_event(&self, event: &StreamEvent<T, E>) {
        let cell = &self.stream.cell;
        // Synchronous broadcasts cannot start a second event while notifying
        // the current listener list. Recover the guard if a callback panics.
        if cell.dispatching.replace(true) {
            return;
        }
        struct DispatchGuard<'a>(&'a Cell<bool>);
        impl Drop for DispatchGuard<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }
        let _guard = DispatchGuard(&cell.dispatching);
        let listeners: Vec<_> = {
            let mut listeners = cell.listeners.borrow_mut();
            listeners.retain(|listener| listener.strong_count() > 0);
            let live = listeners.iter().filter_map(Weak::upgrade).collect();
            if cell.closed.get() {
                listeners.clear();
            }
            live
        };
        for listener in listeners {
            if listener.active.get() {
                (listener.callback)(event);
            }
        }
    }
}

/// Flutter's `StreamBuilderBase`: folds the interaction with a stream into
/// a summary and builds from it.
///
/// Turn an implementation into a widget with
/// [`StreamBuilderBase::into_widget`].
pub trait StreamBuilderBase: Sized + 'static {
    type Data: 'static;
    type Error: 'static;
    type Summary: Clone + 'static;

    /// The stream to follow. Replacing it with another reconnects.
    fn stream(&self) -> Option<UiStream<Self::Data, Self::Error>>;

    /// The summary before any interaction.
    fn initial(&self) -> Self::Summary;

    /// The stream was subscribed to.
    fn after_connected(&self, current: Self::Summary) -> Self::Summary {
        current
    }

    fn after_data(&self, current: Self::Summary, data: Self::Data) -> Self::Summary;

    fn after_error(&self, current: Self::Summary, _error: Self::Error) -> Self::Summary {
        current
    }

    /// A stream error with a supplied trace. Existing folds that do not
    /// inspect traces continue to receive the error through `after_error`.
    fn after_error_with_stack_trace(
        &self,
        current: Self::Summary,
        error: Self::Error,
        _stack_trace: Rc<str>,
    ) -> Self::Summary {
        self.after_error(current, error)
    }

    /// The stream closed.
    fn after_done(&self, current: Self::Summary) -> Self::Summary {
        current
    }

    /// The builder stopped following a stream.
    fn after_disconnected(&self, current: Self::Summary) -> Self::Summary {
        current
    }

    fn build(&self, context: &BuildContext<'_>, summary: &Self::Summary) -> Widget;

    /// The widget that follows [`StreamBuilderBase::stream`].
    fn into_widget(self) -> Widget
    where
        Self::Data: Clone,
        Self::Error: Clone,
    {
        stream_builder_widget(self)
    }
}

struct StreamBuilderState<B: StreamBuilderBase> {
    config: RefCell<Option<Rc<B>>>,
    stream: RefCell<Option<UiStream<B::Data, B::Error>>>,
    subscription: RefCell<Option<UiStreamSubscription<B::Data, B::Error>>>,
    summary: RefCell<Option<B::Summary>>,
    changes: DependencySource,
}

impl<B: StreamBuilderBase> RetainedState for StreamBuilderState<B> {
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}
}

impl<B: StreamBuilderBase> StreamBuilderState<B>
where
    B::Data: Clone,
    B::Error: Clone,
{
    fn fold(&self, step: impl FnOnce(&B, B::Summary) -> B::Summary) {
        let config = self
            .config
            .borrow()
            .clone()
            .expect("the stream builder is configured before it listens");
        let mut summary = self.summary.borrow_mut();
        let current = summary.take().expect("the summary starts at `initial`");
        *summary = Some(step(&config, current));
        drop(summary);
        self.changes.notify();
    }

    /// `initState` and `didUpdateWidget`.
    fn update(self: &Rc<Self>, config: &Rc<B>) {
        *self.config.borrow_mut() = Some(config.clone());
        let first = self.summary.borrow().is_none();
        if first {
            *self.summary.borrow_mut() = Some(config.initial());
        }
        let stream = config.stream();
        if !first && *self.stream.borrow() == stream {
            return;
        }
        // `_unsubscribe`, then `_subscribe`.
        if self.subscription.borrow_mut().take().is_some() {
            self.fold(B::after_disconnected);
        }
        self.stream.borrow_mut().clone_from(&stream);
        if let Some(stream) = stream {
            self.fold(B::after_connected);
            let weak = Rc::downgrade(self);
            let subscription = stream.listen(move |event| {
                let Some(state) = weak.upgrade() else {
                    return;
                };
                match event {
                    StreamEvent::Data(data) => {
                        state.fold(|config, current| config.after_data(current, data.clone()));
                    }
                    StreamEvent::Error(error) => {
                        state.fold(|config, current| config.after_error(current, error.clone()));
                    }
                    StreamEvent::ErrorWithStackTrace { error, stack_trace } => {
                        state.fold(|config, current| {
                            config.after_error_with_stack_trace(
                                current,
                                error.clone(),
                                stack_trace.clone(),
                            )
                        });
                    }
                    StreamEvent::Done => state.fold(B::after_done),
                }
            });
            *self.subscription.borrow_mut() = Some(subscription);
        }
    }
}

fn stream_builder_widget<B: StreamBuilderBase>(widget: B) -> Widget
where
    B::Data: Clone,
    B::Error: Clone,
{
    let config = Rc::new(widget);
    Widget::retained_builder(
        |_| StreamBuilderState::<B> {
            config: RefCell::new(None),
            stream: RefCell::new(None),
            subscription: RefCell::new(None),
            summary: RefCell::new(None),
            changes: DependencySource::default(),
        },
        move |state, context, _| {
            state.update(&config);
            state.changes.track();
            let summary = state.summary.borrow().clone().expect("summary");
            config.build(context, &summary)
        },
        false,
    )
}

/// Flutter's `StreamBuilder`: builds from the latest [`AsyncSnapshot`] of
/// `stream`. The snapshot is waiting once connected, active with each data
/// or error event, and done when the stream closes.
pub struct StreamBuilder<T, E> {
    stream: Option<UiStream<T, E>>,
    initial_data: Option<T>,
    builder: AsyncWidgetBuilder<T, E>,
}

impl<T: Clone + 'static, E: Clone + 'static> StreamBuilder<T, E> {
    #[must_use]
    pub fn new<W: Into<Widget>>(
        stream: Option<UiStream<T, E>>,
        builder: impl for<'a> Fn(&BuildContext<'a>, &AsyncSnapshot<T, E>) -> W + 'static,
    ) -> Self {
        Self {
            stream,
            initial_data: None,
            builder: Rc::new(move |context, snapshot| builder(context, snapshot).into()),
        }
    }

    /// The data of the first snapshot, before any event.
    #[must_use]
    pub fn initial_data(mut self, data: T) -> Self {
        self.initial_data = Some(data);
        self
    }
}

impl<T: Clone + 'static, E: Clone + 'static> StreamBuilderBase for StreamBuilder<T, E> {
    type Data = T;
    type Error = E;
    type Summary = AsyncSnapshot<T, E>;

    fn stream(&self) -> Option<UiStream<T, E>> {
        self.stream.clone()
    }

    fn initial(&self) -> AsyncSnapshot<T, E> {
        self.initial_data
            .clone()
            .map_or_else(AsyncSnapshot::nothing, |data| {
                AsyncSnapshot::with_data(ConnectionState::None, data)
            })
    }

    fn after_connected(&self, current: AsyncSnapshot<T, E>) -> AsyncSnapshot<T, E> {
        current.in_state(ConnectionState::Waiting)
    }

    fn after_data(&self, _: AsyncSnapshot<T, E>, data: T) -> AsyncSnapshot<T, E> {
        AsyncSnapshot::with_data(ConnectionState::Active, data)
    }

    fn after_error(&self, _: AsyncSnapshot<T, E>, error: E) -> AsyncSnapshot<T, E> {
        AsyncSnapshot::with_error(ConnectionState::Active, error)
    }

    fn after_error_with_stack_trace(
        &self,
        _: AsyncSnapshot<T, E>,
        error: E,
        stack_trace: Rc<str>,
    ) -> AsyncSnapshot<T, E> {
        AsyncSnapshot::with_error_and_stack_trace(ConnectionState::Active, error, stack_trace)
    }

    fn after_done(&self, current: AsyncSnapshot<T, E>) -> AsyncSnapshot<T, E> {
        current.in_state(ConnectionState::Done)
    }

    fn after_disconnected(&self, current: AsyncSnapshot<T, E>) -> AsyncSnapshot<T, E> {
        current.in_state(ConnectionState::None)
    }

    fn build(&self, context: &BuildContext<'_>, summary: &AsyncSnapshot<T, E>) -> Widget {
        (self.builder)(context, summary)
    }
}

impl<T: Clone + 'static, E: Clone + 'static> From<StreamBuilder<T, E>> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: StreamBuilder<T, E>) -> Self {
        value.into_widget()
    }
}
