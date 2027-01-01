//! Flutter's image stream (`painting/image_stream.dart`): the loading state
//! of one provider resolution, observed on the UI thread.
//!
//! An [`ImageStream`] starts loading and ends ready or failed. Providers
//! that load synchronously return a stream that is already complete; others
//! return a loading stream and complete it later through its
//! [`ImageStreamCompleter`], from a UI-thread callback such as the runtime's
//! task completion. Reading [`ImageStream::state`] inside a build makes the
//! build depend on the stream, so each change rebuilds it on the next frame.
//! Providers that produce multiple frames use an ImageFramePublisher.

use std::{
    any::Any,
    cell::{Cell, OnceCell, RefCell},
    collections::{BTreeMap, VecDeque},
    fmt,
    hash::{Hash, Hasher},
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    rc::{Rc, Weak},
    sync::Arc,
};

use futures_channel::oneshot;
use incular_animation::scheduler::{Priority, schedule_async_task};
use incular_core::reactivity::DependencySource;

use crate::{ImageConfiguration, ImageError, ImageHandle, ImageProvider, ImageResizeOptions};

/// Flutter's `ImageChunkEvent`: progress of an image still loading.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageChunkEvent {
    /// Bytes received so far.
    pub cumulative_bytes_loaded: u64,
    /// The total, when the source knows it.
    pub expected_total_bytes: Option<u64>,
}

impl ImageChunkEvent {
    /// Progress with a known or unknown total.
    #[must_use]
    pub const fn new(cumulative_bytes_loaded: u64, expected_total_bytes: Option<u64>) -> Self {
        Self {
            cumulative_bytes_loaded,
            expected_total_bytes,
        }
    }
}

/// Where one image resolution stands.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageLoadState {
    /// Still loading, with the latest progress report if any.
    Loading(Option<ImageChunkEvent>),
    /// Decoded and ready to paint.
    Ready(ImageHandle),
    /// Loading or decoding failed.
    Failed(ImageError),
}

type FrameMap = Box<dyn FnOnce(ImageHandle) -> Result<ImageHandle, ImageError>>;
type UnhandledErrorReporter = crate::ImageErrorListener;
type LoadReceiver = oneshot::Receiver<Result<ImageHandle, ImageError>>;
type FailureHook = Box<dyn FnOnce(&ImageError)>;

#[derive(Default)]
struct ErrorPolicy {
    suppressed: Cell<bool>,
    /// Where the current error happened, if its reporter said so.
    stack: RefCell<Option<Rc<str>>>,
    reporter: RefCell<Option<UnhandledErrorReporter>>,
}

struct StreamCell {
    state: RefCell<ImageLoadState>,
    changes: DependencySource,
    frame_changes: OnceCell<DependencySource>,
    pending_frames: OnceCell<PendingFrameListeners>,
    listener_groups: OnceCell<crate::listener::ListenerGroups>,
    chunks: OnceCell<ChunkListeners>,
    errors: OnceCell<ErrorPolicy>,
    completed: Cell<bool>,
    frames_published: Cell<u64>,
    source_frame_offset: Cell<u64>,
    live_listeners: Cell<usize>,
    /// Called when the last live listener leaves.
    abandoned: OnceCell<Rc<dyn Fn()>>,
    /// The stream this one follows after [`ImageStreamCompleter::follow`].
    source: RefCell<Option<ImageStream>>,
    map: RefCell<Option<FrameMap>>,
    /// Kept when a transformed frame releases its source stream.
    mapped_label: OnceCell<Arc<str>>,
}

/// One provider resolution's loading state (Flutter `ImageStream`). Clones
/// share the state; two streams are equal only when one was cloned from the
/// other.
#[derive(Clone)]
pub struct ImageStream {
    cell: Rc<StreamCell>,
    // A decorator can label its own view without relabeling another
    // provider that shares the same stream cell.
    debug_label: Option<Arc<str>>,
}

/// A cache's non-owning reference to one UI-thread stream cell.
pub(crate) struct WeakImageStream(Weak<StreamCell>);

/// An active listener group retains the stream after its first frame.
#[doc(hidden)]
pub struct ImageStreamLiveUse(ImageStream);

impl Drop for ImageStreamLiveUse {
    fn drop(&mut self) {
        self.0.adjust_live_listeners(1, false);
    }
}

impl WeakImageStream {
    pub(crate) fn is_live(&self) -> bool {
        self.0.strong_count() != 0
    }

    pub(crate) fn upgrade(&self) -> Option<ImageStream> {
        self.0.upgrade().map(|cell| ImageStream {
            cell,
            debug_label: None,
        })
    }
}

impl PartialEq for ImageStream {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.cell, &other.cell)
    }
}

impl Eq for ImageStream {}

impl fmt::Debug for ImageStream {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ImageStream")
            .field("state", &*self.cell.state.borrow())
            .field("debug_label", &self.debug_label())
            .finish()
    }
}

impl ImageStream {
    pub(crate) fn downgrade(&self) -> WeakImageStream {
        WeakImageStream(Rc::downgrade(&self.cell))
    }

    pub(crate) fn listener_groups(&self) -> &crate::listener::ListenerGroups {
        self.cell.listener_groups.get_or_init(Default::default)
    }

    /// Keeps this stream live on behalf of an observing framework element.
    #[doc(hidden)]
    #[must_use]
    pub fn retain_listener_group(&self) -> ImageStreamLiveUse {
        self.adjust_live_listeners(1, true);
        ImageStreamLiveUse(self.clone())
    }

    /// Number of actively observing listener groups, including widgets.
    #[must_use]
    pub fn live_listener_count(&self) -> usize {
        self.cell.live_listeners.get()
    }

    /// Calls `abandoned` each time the last live listener leaves. A stream
    /// has one such observer, its loader.
    pub(crate) fn on_abandoned(&self, abandoned: impl Fn() + 'static) {
        let first = self.cell.abandoned.set(Rc::new(abandoned)).is_ok();
        debug_assert!(first, "a stream has one loader");
    }

    /// How many handles and followers keep this stream.
    pub(crate) fn holders(&self) -> usize {
        Rc::strong_count(&self.cell)
    }

    pub(crate) fn has_live_listeners(&self) -> bool {
        self.live_listener_count() != 0
    }

    pub(crate) fn has_live_image_observers(&self) -> bool {
        self.has_live_listeners()
            && !matches!(&*self.cell.state.borrow(), ImageLoadState::Failed(_))
    }

    fn adjust_live_listeners(&self, amount: usize, add: bool) {
        let mut cell = self.cell.clone();
        loop {
            let count = cell.live_listeners.get();
            cell.live_listeners.set(if add {
                count.checked_add(amount).expect("too many image listeners")
            } else {
                count
                    .checked_sub(amount)
                    .expect("active group remains registered")
            });
            if !add
                && cell.live_listeners.get() == 0
                && let Some(abandoned) = cell.abandoned.get()
            {
                abandoned();
            }
            let Some(next) = cell
                .source
                .borrow()
                .as_ref()
                .map(|source| source.cell.clone())
            else {
                break;
            };
            cell = next;
        }
    }

    fn set_source(&self, source: Option<ImageStream>) {
        let previous = self.cell.source.replace(source.clone());
        let live = self.cell.live_listeners.get();
        if live != 0 {
            if let Some(previous) = previous {
                previous.adjust_live_listeners(live, false);
            }
            if let Some(source) = source {
                source.adjust_live_listeners(live, true);
            }
        }
    }

    fn with(state: ImageLoadState) -> Self {
        let completed = !matches!(state, ImageLoadState::Loading(_));
        let frames_published = u64::from(matches!(&state, ImageLoadState::Ready(_)));
        Self {
            cell: Rc::new(StreamCell {
                state: RefCell::new(state),
                changes: DependencySource::default(),
                frame_changes: OnceCell::new(),
                pending_frames: OnceCell::new(),
                listener_groups: OnceCell::new(),
                chunks: OnceCell::new(),
                errors: OnceCell::new(),
                completed: Cell::new(completed),
                frames_published: Cell::new(frames_published),
                source_frame_offset: Cell::new(0),
                live_listeners: Cell::new(0),
                abandoned: OnceCell::new(),
                source: RefCell::new(None),
                map: RefCell::new(None),
                mapped_label: OnceCell::new(),
            }),
            debug_label: None,
        }
    }

    /// Adds diagnostic provenance without changing the loading state or identity.
    #[must_use]
    pub fn with_debug_label(mut self, label: impl Into<Arc<str>>) -> Self {
        self.debug_label = Some(label.into());
        self
    }

    /// A label for the resolved source, if provided.
    #[must_use]
    pub fn debug_label(&self) -> Option<Arc<str>> {
        self.debug_label
            .clone()
            .or_else(|| self.cell.mapped_label.get().cloned())
            .or_else(|| {
                self.cell
                    .source
                    .borrow()
                    .as_ref()
                    .and_then(Self::debug_label)
            })
    }

    /// Sets this stream's fallback error reporter. An active grouped
    /// listener with an error handler receives the failure instead.
    /// This does not change the failed state or other streams.
    pub fn set_unhandled_error_reporter(
        &self,
        report: impl Fn(ImageError, Option<Rc<str>>) + 'static,
    ) {
        let policy = self.cell.errors.get_or_init(ErrorPolicy::default);
        let previous = policy.reporter.replace(Some(Rc::new(report)));
        drop(previous);
    }

    /// A loading stream and the completer that finishes it.
    #[must_use]
    pub fn loading() -> (Self, ImageStreamCompleter) {
        let stream = Self::with(ImageLoadState::Loading(None));
        let completer = ImageStreamCompleter {
            stream: stream.clone(),
        };
        (stream, completer)
    }

    /// Starts a stream whose provider can publish distinct decoded frames
    /// after its first successful decode. The one-shot completer's
    /// terminal behavior is unchanged.
    #[must_use]
    pub fn frame_sequence() -> (Self, ImageFramePublisher) {
        let stream = Self::with(ImageLoadState::Loading(None));
        let publisher = ImageFramePublisher(Rc::new(FramePublisherState {
            stream: stream.clone(),
            queue: RefCell::new(VecDeque::new()),
            publishing: Cell::new(false),
            terminal_failure: Cell::new(false),
        }));
        (stream, publisher)
    }

    /// A stream that is already ready, as a synchronous provider returns.
    #[must_use]
    pub fn ready(image: ImageHandle) -> Self {
        Self::with(ImageLoadState::Ready(image))
    }

    /// A stream that already failed.
    #[must_use]
    pub fn failed(error: ImageError) -> Self {
        Self::with(ImageLoadState::Failed(error))
    }

    /// A completed stream from a synchronous load.
    #[must_use]
    pub fn from_result(result: Result<ImageHandle, ImageError>) -> Self {
        match result {
            Ok(image) => Self::ready(image),
            Err(error) => Self::failed(error),
        }
    }

    /// Resolves a source key on a worker or inline, then attaches the
    /// canonical stream on the UI thread.
    ///
    /// A custom provider can use this to keep key lookup separate from
    /// cache lookup or loading. If the key lookup fails, the returned
    /// stream fails without calling the loader. When key lookup succeeds,
    /// the loader runs even if the original consumer has been dropped,
    /// so cached work can still be shared by another consumer.
    #[must_use]
    pub fn from_source_key_callback<K: Send + 'static>(
        start: impl FnOnce(Box<dyn FnOnce(Result<K, ImageError>) + Send>),
        resolve: impl FnOnce(K) -> ImageStream + 'static,
    ) -> Self {
        let (send, mut receive) = oneshot::channel();
        start(Box::new(move |outcome| {
            let _ = send.send(outcome);
        }));
        match receive.try_recv() {
            Ok(Some(Ok(key))) => return resolve(key),
            Ok(Some(Err(error))) => return Self::failed(error),
            Err(_) => return Self::failed(abandoned_image_load()),
            Ok(None) => {}
        }

        let stream = Self::with(ImageLoadState::Loading(None));
        let owner = stream.downgrade();
        drop(schedule_async_task(
            move || async move {
                let result = receive
                    .await
                    .unwrap_or_else(|_| Err(abandoned_image_load()));
                match result {
                    Ok(key) => {
                        let source = resolve(key);
                        if let Some(stream) = owner.upgrade() {
                            ImageStreamCompleter { stream }.follow(&source);
                        }
                    }
                    Err(error) => {
                        if let Some(stream) = owner.upgrade() {
                            ImageStreamCompleter { stream }.fail(error);
                        }
                    }
                }
            },
            Priority::ANIMATION,
        ));
        stream
    }

    /// Resolves a one-shot image callback into a UI-thread stream. A
    /// synchronous completion is already ready or failed when this returns;
    /// delayed completions wake the UI scheduler and invalidate listeners
    /// on the owning thread rather than mutating UI state from a loader.
    #[must_use]
    pub fn from_load_callback(start: impl FnOnce(crate::ImageLoadCallback)) -> Self {
        let (send, receive) = oneshot::channel();
        start(Box::new(move |outcome| {
            let _ = send.send(outcome);
        }));
        Self::from_load_receiver(receive)
    }

    pub(crate) fn from_load_receiver(
        receive: oneshot::Receiver<Result<ImageHandle, ImageError>>,
    ) -> Self {
        Self::from_load_receiver_with_failure(receive, None)
    }

    pub(crate) fn from_load_receiver_with_failure(
        mut receive: LoadReceiver,
        on_failure: Option<FailureHook>,
    ) -> Self {
        match receive.try_recv() {
            Ok(Some(result)) => {
                if let Err(error) = &result
                    && let Some(notify) = on_failure
                {
                    notify(error);
                }
                return Self::from_result(result);
            }
            Err(_) => {
                let error = abandoned_image_load();
                if let Some(notify) = on_failure {
                    notify(&error);
                }
                return Self::failed(error);
            }
            Ok(None) => {}
        }

        let stream = Self::with(ImageLoadState::Loading(None));
        let owner = Rc::downgrade(&stream.cell);
        // The scheduler owns the task independently of its returned future.
        // The weak cell prevents a transport from retaining an unmounted image.
        drop(schedule_async_task(
            move || async move {
                let result = receive
                    .await
                    .unwrap_or_else(|_| Err(abandoned_image_load()));
                if let Err(error) = &result
                    && let Some(notify) = on_failure
                {
                    notify(error);
                }
                if let Some(cell) = owner.upgrade() {
                    let state = match result {
                        Ok(image) => ImageLoadState::Ready(image),
                        Err(error) => ImageLoadState::Failed(error),
                    };
                    Self {
                        cell,
                        debug_label: None,
                    }
                    .set(state);
                }
            },
            Priority::ANIMATION,
        ));
        stream
    }

    /// Transforms a single decoded frame on the receiving UI thread.
    /// Pending progress and source failures are preserved. A ready frame
    /// is mapped once, even if several widget builds read this stream.
    #[must_use]
    pub fn map_image(
        self,
        map: impl FnOnce(ImageHandle) -> Result<ImageHandle, ImageError> + 'static,
    ) -> Self {
        if self.is_completed() {
            let mut mapped = match self.state() {
                ImageLoadState::Ready(image) => Self::from_result(map(image)),
                ImageLoadState::Failed(error) => {
                    let mapped = Self::failed(error);
                    mapped.set_error_stack(self.error_stack());
                    mapped
                }
                ImageLoadState::Loading(_) => unreachable!("complete stream has an outcome"),
            };
            mapped.debug_label = self.debug_label();
            return mapped;
        }
        let mapped = Self::with(ImageLoadState::Loading(None));
        mapped.set_source(Some(self));
        *mapped.cell.map.borrow_mut() = Some(Box::new(map));
        mapped
    }

    /// Attaches an existing decoder or completed result to this stream.
    /// The first source wins; another completer or a cyclic source is rejected.
    pub fn set_completer(&self, completer: &ImageStreamCompleter) -> bool {
        ImageStreamCompleter {
            stream: self.clone(),
        }
        .follow(&completer.stream)
    }

    /// Whether an explicit source has been assigned, including one that
    /// has not delivered a frame yet.
    #[doc(hidden)]
    #[must_use]
    pub fn has_assigned_source(&self) -> bool {
        self.cell.source.borrow().is_some()
    }

    /// The current state. Reading it inside a build makes the build depend
    /// on this stream.
    #[must_use]
    pub fn state(&self) -> ImageLoadState {
        self.read_state(true, true)
    }

    /// Reads the frame or failure, observing completion but not progress
    /// reports. Decoration painters do not show loading indicators.
    #[must_use]
    pub fn frame_state(&self) -> ImageLoadState {
        self.read_state(false, true)
    }

    /// Number of decoded frame events seen on this stream, including events
    /// coalesced into the same rendered frame. Errors and chunks do not count.
    #[must_use]
    pub fn frames_published(&self) -> u64 {
        self.source().map_or_else(
            || self.cell.frames_published.get(),
            |source| {
                source
                    .frames_published()
                    .saturating_sub(self.cell.source_frame_offset.get())
            },
        )
    }

    /// Whether a new consumer can synchronously receive a ready frame.
    #[must_use]
    pub fn has_ready_frame(&self) -> bool {
        matches!(self.read_state(false, false), ImageLoadState::Ready(_))
    }

    fn record_frame(&self) {
        let count = &self.cell.frames_published;
        count.set(count.get().saturating_add(1));
    }

    /// Listens once for a decoded frame or its error, not for download
    /// progress. The second callback argument is true if the outcome was
    /// already available when the listener was attached. Drop the token to
    /// cancel a pending listener. Once frame delivery starts, the captured
    /// listeners still receive that outcome even if a callback removes them.
    pub fn listen_frame(
        &self,
        listener: impl FnOnce(Result<ImageHandle, ImageError>, bool) + 'static,
    ) -> ImageFrameSubscription {
        self.listen_frame_with_error_handler(false, listener)
    }

    /// Registers a one-shot framework callback that can handle the stream
    /// error itself, rather than invoking the stream's fallback reporter.
    #[doc(hidden)]
    pub fn listen_frame_with_error_handler(
        &self,
        handles_error: bool,
        listener: impl FnOnce(Result<ImageHandle, ImageError>, bool) + 'static,
    ) -> ImageFrameSubscription {
        let binding = Rc::new(ImageFrameBinding {
            stream: RefCell::new(Some(self.clone())),
            callback: RefCell::new(Some(Box::new(listener))),
            registration: RefCell::new(None),
            handles_error,
        });
        binding.refresh(true);
        ImageFrameSubscription { binding }
    }

    /// Remembers that a consumer presents a failure itself. This only
    /// suppresses the pending completer's unhandled report; the error still
    /// reaches the stream state and any active listener.
    pub fn suppress_unhandled_errors(&self) {
        let leaf = self.leaf();
        if !leaf.completed.get() {
            leaf.errors
                .get_or_init(ErrorPolicy::default)
                .suppressed
                .set(true);
        }
    }

    /// The stack trace given to [`ImageStreamCompleter::fail_with_stack`],
    /// if the stream failed that way.
    #[must_use]
    pub fn error_stack(&self) -> Option<Rc<str>> {
        let leaf = self.leaf();
        leaf.errors.get()?.stack.borrow().clone()
    }

    fn set_error_stack(&self, stack: Option<Rc<str>>) {
        if stack.is_some() {
            self.cell
                .errors
                .get_or_init(ErrorPolicy::default)
                .stack
                .replace(stack);
        }
    }

    /// Receives new progress reports, without replaying the latest snapshot.
    /// Reading the stream's state remains the way to obtain existing progress.
    /// Identical consecutive reports are still events. Listener changes
    /// made during an event take effect on the next report.
    pub fn listen_chunks(
        &self,
        callback: impl Fn(ImageChunkEvent) + 'static,
    ) -> ImageChunkSubscription {
        let listeners = self.cell.chunks.get_or_init(ChunkListeners::default);
        let id = listeners.next_id.get();
        listeners
            .next_id
            .set(id.checked_add(1).expect("too many image chunk listeners"));
        Rc::make_mut(&mut listeners.active.borrow_mut()).push((id, Rc::new(callback)));
        self.bind_chunk_source();
        ImageChunkSubscription {
            owner: Rc::downgrade(&self.cell),
            id,
        }
    }

    /// Whether any active listener receives new progress from this stream.
    #[must_use]
    pub fn has_chunk_listeners(&self) -> bool {
        self.cell
            .chunks
            .get()
            .is_some_and(|listeners| !listeners.active.borrow().is_empty())
    }

    fn bind_chunk_source(&self) {
        let Some(listeners) = self.cell.chunks.get() else {
            return;
        };
        if listeners.active.borrow().is_empty() || listeners.upstream.borrow().is_some() {
            return;
        }
        let Some(source) = self.source() else {
            return;
        };
        let owner = Rc::downgrade(&self.cell);
        let upstream = source.listen_chunks(move |event| {
            if let Some(cell) = owner.upgrade() {
                cell.deliver_chunk(event);
            }
        });
        *listeners.upstream.borrow_mut() = Some(upstream);
    }

    #[doc(hidden)]
    #[must_use]
    pub fn untracked_state(&self) -> ImageLoadState {
        self.read_state(false, false)
    }

    fn read_state(&self, include_progress: bool, track: bool) -> ImageLoadState {
        if include_progress && track {
            self.cell.changes.track();
        } else if track {
            self.cell
                .frame_changes
                .get_or_init(DependencySource::default)
                .track();
        }
        if let Some(source) = self.source() {
            let outcome = source.read_state(include_progress, track);
            let map = if matches!(outcome, ImageLoadState::Loading(_)) {
                None
            } else {
                self.cell.map.borrow_mut().take()
            };
            if let Some(map) = map {
                let outcome = match outcome {
                    ImageLoadState::Ready(image) => match map(image) {
                        Ok(image) => ImageLoadState::Ready(image),
                        Err(error) => ImageLoadState::Failed(error),
                    },
                    other => {
                        self.set_error_stack(source.error_stack());
                        other
                    }
                };
                if let Some(label) = source.debug_label() {
                    let _ = self.cell.mapped_label.set(label);
                }
                self.cell.completed.set(true);
                self.set_source(None);
                if matches!(&outcome, ImageLoadState::Ready(_)) {
                    self.record_frame();
                }
                *self.cell.state.borrow_mut() = outcome.clone();
                if let Some(listeners) = self.cell.chunks.get() {
                    let upstream = listeners.upstream.borrow_mut().take();
                    drop(upstream);
                }
                return outcome;
            }
            return outcome;
        }
        match &*self.cell.state.borrow() {
            ImageLoadState::Loading(_) if !include_progress => ImageLoadState::Loading(None),
            state => state.clone(),
        }
    }

    fn source(&self) -> Option<ImageStream> {
        self.cell.source.borrow().clone()
    }

    fn leaf(&self) -> Rc<StreamCell> {
        let mut leaf = self.clone();
        while let Some(next) = leaf.source() {
            leaf = next;
        }
        leaf.cell
    }

    /// Whether `other` is this stream or one it follows.
    fn reaches(&self, other: &Self) -> bool {
        self == other || self.source().is_some_and(|source| source.reaches(other))
    }

    /// Whether the stream is ready or failed. A widget that finds its stream
    /// already complete when it subscribes treats the image as synchronously
    /// loaded, as Flutter's `synchronousCall` does for cached images.
    #[must_use]
    pub fn is_completed(&self) -> bool {
        self.source()
            .map_or_else(|| self.cell.completed.get(), |source| source.is_completed())
    }

    fn unhandled_error_report(&self, state: &ImageLoadState) -> Option<impl FnOnce() + use<>> {
        let ImageLoadState::Failed(error) = state else {
            return None;
        };
        let policy = self
            .cell
            .errors
            .get()
            .filter(|policy| !policy.suppressed.get())?;
        let report = policy.reporter.borrow().clone()?;
        let (error, stack) = (error.clone(), policy.stack.borrow().clone());
        Some(move || report(error, stack))
    }

    fn set(&self, state: ImageLoadState) -> bool {
        if self.cell.completed.get() || self.cell.source.borrow().is_some() {
            return false;
        }
        let chunk = match &state {
            ImageLoadState::Loading(event) => *event,
            _ => None,
        };
        let unhandled = self.unhandled_error_report(&state);
        let completes = !matches!(state, ImageLoadState::Loading(_));
        if matches!(&state, ImageLoadState::Ready(_)) {
            self.record_frame();
        }
        *self.cell.state.borrow_mut() = state;
        self.cell.completed.set(completes);
        let listeners = if completes {
            self.cell.take_frame_listeners()
        } else {
            Vec::new()
        };
        if let Some(chunk) = chunk {
            self.cell.deliver_chunk(chunk);
        }
        self.cell.changes.notify();
        if completes && let Some(changes) = self.cell.frame_changes.get() {
            changes.notify();
        }
        let unhandled =
            unhandled.filter(|_| !listeners.iter().any(|binding| binding.handles_error));
        deliver_frames(listeners);
        if let Some(report) = unhandled {
            report();
        }
        true
    }
}

type ImageChunkCallback = Rc<dyn Fn(ImageChunkEvent)>;

#[derive(Default)]
struct ChunkListeners {
    next_id: Cell<u64>,
    active: RefCell<Rc<Vec<(u64, ImageChunkCallback)>>>,
    upstream: RefCell<Option<ImageChunkSubscription>>,
}

impl StreamCell {
    fn deliver_chunk(&self, event: ImageChunkEvent) {
        let Some(listeners) = self.chunks.get() else {
            return;
        };
        // Hold a snapshot, not a borrow. An application callback may
        // add or remove observers, including its own subscription.
        let snapshot = Rc::clone(&listeners.active.borrow());
        for (_, callback) in snapshot.iter() {
            callback(event);
        }
    }
}

/// Retains one live progress listener. Drop to stop future reports.
#[must_use = "keep the subscription alive while listening for image progress"]
pub struct ImageChunkSubscription {
    owner: Weak<StreamCell>,
    id: u64,
}

impl Drop for ImageChunkSubscription {
    fn drop(&mut self) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let Some(listeners) = owner.chunks.get() else {
            return;
        };
        let (removed, empty) = {
            let mut active = listeners.active.borrow_mut();
            let active = Rc::make_mut(&mut active);
            let Some(index) = active.iter().position(|(id, _)| *id == self.id) else {
                return;
            };
            (active.remove(index), active.is_empty())
        };
        if empty {
            let upstream = listeners.upstream.borrow_mut().take();
            drop(upstream);
        }
        // A captured destructor may itself own a subscription on this
        // stream. Release it only after dropping the registry borrow.
        drop(removed);
    }
}

type ImageFrameCallback = Box<dyn FnOnce(Result<ImageHandle, ImageError>, bool)>;

#[derive(Default)]
struct PendingFrameListeners {
    next_id: Cell<u64>,
    bindings: RefCell<BTreeMap<u64, Weak<ImageFrameBinding>>>,
}

impl StreamCell {
    fn take_frame_listeners(&self) -> Vec<Rc<ImageFrameBinding>> {
        self.pending_frames.get().map_or_else(Vec::new, |pending| {
            std::mem::take(&mut *pending.bindings.borrow_mut())
                .into_values()
                .filter_map(|binding| binding.upgrade())
                .collect()
        })
    }
}

fn deliver_frames(listeners: Vec<Rc<ImageFrameBinding>>) {
    let mut failure = None;
    for binding in listeners {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| binding.refresh(false))) {
            failure.get_or_insert(panic);
        }
    }
    if let Some(panic) = failure {
        resume_unwind(panic);
    }
}

struct FrameRegistration {
    cell: Weak<StreamCell>,
    id: u64,
}

impl Drop for FrameRegistration {
    fn drop(&mut self) {
        if let Some(cell) = self.cell.upgrade()
            && let Some(pending) = cell.pending_frames.get()
        {
            pending.bindings.borrow_mut().remove(&self.id);
        }
    }
}

/// Owns one listener for an image stream's first outcome.
#[must_use = "keep the subscription alive until the image arrives"]
pub struct ImageFrameSubscription {
    binding: Rc<ImageFrameBinding>,
}

impl Drop for ImageFrameSubscription {
    fn drop(&mut self) {
        // A dispatch snapshot can still own the callback after removal.
        self.binding.registration.borrow_mut().take();
    }
}

struct ImageFrameBinding {
    stream: RefCell<Option<ImageStream>>,
    callback: RefCell<Option<ImageFrameCallback>>,
    registration: RefCell<Option<FrameRegistration>>,
    handles_error: bool,
}

impl ImageFrameBinding {
    fn bind_pending(self: &Rc<Self>, leaf: &Rc<StreamCell>) {
        let pending = leaf
            .pending_frames
            .get_or_init(PendingFrameListeners::default);
        let id = pending.next_id.get();
        pending
            .next_id
            .set(id.checked_add(1).expect("too many image frame listeners"));
        pending
            .bindings
            .borrow_mut()
            .insert(id, Rc::downgrade(self));
        *self.registration.borrow_mut() = Some(FrameRegistration {
            cell: Rc::downgrade(leaf),
            id,
        });
    }

    fn refresh(self: &Rc<Self>, synchronous: bool) {
        let Some(stream) = self.stream.borrow().clone() else {
            return;
        };
        let result = match stream.read_state(false, false) {
            ImageLoadState::Loading(_) => {
                self.bind_pending(&stream.leaf());
                return;
            }
            ImageLoadState::Ready(image) => Ok(image),
            ImageLoadState::Failed(error) => Err(error),
        };
        self.registration.borrow_mut().take();
        self.stream.borrow_mut().take();
        let callback = self.callback.borrow_mut().take();
        if let Some(callback) = callback {
            callback(result, synchronous);
        }
    }
}

fn abandoned_image_load() -> ImageError {
    ImageError::Io("image loader disconnected before delivering a result".into())
}

enum FramePublication {
    Frame(ImageHandle),
    RecoverableError(ImageError),
}

struct FramePublisherState {
    stream: ImageStream,
    queue: RefCell<VecDeque<FramePublication>>,
    publishing: Cell<bool>,
    terminal_failure: Cell<bool>,
}

/// Source of a provider's decoded frames. Repeating a clone of the
/// current frame does not invalidate consumers or request another paint.
#[derive(Clone)]
pub struct ImageFramePublisher(Rc<FramePublisherState>);

impl ImageFramePublisher {
    /// Publishes a distinct image. Reentrant sends are delivered after the
    /// current one, so all first-frame callbacks see the same initial frame.
    pub fn publish(&self, image: ImageHandle) -> bool {
        let state = &*self.0;
        if state.terminal_failure.get() {
            return false;
        }
        let duplicate = match state.queue.borrow().back() {
            Some(FramePublication::Frame(queued)) => queued == &image,
            Some(FramePublication::RecoverableError(_)) => false,
            None => matches!(
                &*state.stream.cell.state.borrow(),
                ImageLoadState::Ready(current) if current == &image
            ),
        };
        if duplicate {
            return false;
        }
        self.enqueue(FramePublication::Frame(image));
        true
    }

    /// Publishes an explicit animation frame even if its pixels are shared
    /// with the previous frame. Use [Self::publish] for deduplicated updates.
    pub fn publish_frame(&self, image: ImageHandle) -> bool {
        if self.0.terminal_failure.get() {
            return false;
        }
        self.enqueue(FramePublication::Frame(image));
        true
    }

    /// Reports download progress independently of published frames. Once a
    /// frame is ready, its pixels remain ready while chunk listeners are
    /// notified; readers that only watch frames are not invalidated.
    pub fn report_chunk(&self, chunk: ImageChunkEvent) -> bool {
        let state = &*self.0;
        if state.terminal_failure.get() {
            return false;
        }
        if state.stream.cell.completed.get() {
            state.stream.cell.deliver_chunk(chunk);
            true
        } else {
            state.stream.set(ImageLoadState::Loading(Some(chunk)))
        }
    }

    /// Reports an error to current receivers without closing a frame sequence.
    /// A later frame clears the error. First-outcome listeners remain
    /// one-shot; continuing widgets observe the stream state instead.
    pub fn publish_recoverable_error(&self, error: ImageError) -> bool {
        if self.0.terminal_failure.get() {
            return false;
        }
        self.enqueue(FramePublication::RecoverableError(error));
        true
    }

    fn enqueue(&self, event: FramePublication) {
        let state = &*self.0;
        state.queue.borrow_mut().push_back(event);
        if state.publishing.replace(true) {
            return;
        }
        struct PublishGuard<'a>(&'a FramePublisherState);
        impl Drop for PublishGuard<'_> {
            fn drop(&mut self) {
                self.0.publishing.set(false);
                // Only nonempty if an observer unwound during delivery.
                self.0.queue.borrow_mut().clear();
            }
        }
        let _guard = PublishGuard(state);
        loop {
            let event = state.queue.borrow_mut().pop_front();
            let Some(event) = event else { break };
            let outcome = match event {
                FramePublication::Frame(frame) => ImageLoadState::Ready(frame),
                FramePublication::RecoverableError(error) => ImageLoadState::Failed(error),
            };
            if state.stream.cell.completed.get() {
                let unhandled = state.stream.unhandled_error_report(&outcome);
                if matches!(&outcome, ImageLoadState::Ready(_)) {
                    state.stream.record_frame();
                }
                *state.stream.cell.state.borrow_mut() = outcome;
                state.stream.cell.changes.notify();
                if let Some(changes) = state.stream.cell.frame_changes.get() {
                    changes.notify();
                }
                if let Some(report) = unhandled {
                    report();
                }
            } else {
                state.stream.set(outcome);
            }
        }
    }

    /// Permanently fails a sequence that has not published its first outcome.
    pub fn fail_before_first_frame(&self, error: ImageError) -> bool {
        if self.0.stream.is_completed() {
            return false;
        }
        self.0.terminal_failure.set(true);
        self.0.stream.set(ImageLoadState::Failed(error))
    }
}

/// Reports progress and the outcome of a loading [`ImageStream`]
/// (Flutter's `ImageStreamCompleter`). A stream completes once; reports
/// after that are ignored and return `false`.
pub struct ImageStreamCompleter {
    stream: ImageStream,
}

impl fmt::Debug for ImageStreamCompleter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ImageStreamCompleter")
            .field("stream", &self.stream)
            .finish()
    }
}

impl ImageStreamCompleter {
    /// The stream this completer finishes.
    #[must_use]
    pub fn stream(&self) -> ImageStream {
        self.stream.clone()
    }

    /// Sets the report destination for errors this completer encounters
    /// without an active grouped error callback. This is independent of
    /// the stream's typed failed state and does not redirect other streams.
    pub fn set_unhandled_error_reporter(
        &self,
        report: impl Fn(ImageError, Option<Rc<str>>) + 'static,
    ) {
        self.stream.set_unhandled_error_reporter(report);
    }

    /// Flutter `reportImageChunkEvent`.
    pub fn report_chunk(&self, event: ImageChunkEvent) -> bool {
        self.stream.set(ImageLoadState::Loading(Some(event)))
    }

    /// Completes the stream with a decoded image.
    pub fn complete(&self, image: ImageHandle) -> bool {
        self.stream.set(ImageLoadState::Ready(image))
    }

    /// Completes the stream with an error (Flutter `reportError`).
    pub fn fail(&self, error: ImageError) -> bool {
        self.stream.set(ImageLoadState::Failed(error))
    }

    /// Like [`Self::fail`], with the stack trace of the failure. Error
    /// listeners receive it with the error, also when they attach later.
    pub fn fail_with_stack(&self, error: ImageError, stack: impl Into<Rc<str>>) -> bool {
        let cell = &self.stream.cell;
        if cell.completed.get() || cell.source.borrow().is_some() {
            return false;
        }
        self.stream.set_error_stack(Some(stack.into()));
        self.fail(error)
    }

    /// Makes the stream follow `source` from now on, reporting its state
    /// instead of its own, as Flutter's `ImageStream.setCompleter` hands a
    /// stream to the completer of a deferred resolution. Builds that read
    /// the stream rebuild once now and then on each change of `source`.
    /// Returns `false` without effect when the stream already completed or
    /// follows a stream, or when `source` is or follows this stream.
    pub fn follow(&self, source: &ImageStream) -> bool {
        let stream = &self.stream;
        if stream.cell.completed.get()
            || stream.cell.source.borrow().is_some()
            || source.reaches(stream)
        {
            return false;
        }
        if stream
            .cell
            .errors
            .get()
            .is_some_and(|policy| policy.suppressed.get())
        {
            source.suppress_unhandled_errors();
        }
        let frames_to_skip = if source.has_ready_frame() {
            source.frames_published().saturating_sub(1)
        } else {
            source.frames_published()
        };
        stream.cell.source_frame_offset.set(frames_to_skip);
        let mut listeners = stream.cell.take_frame_listeners();
        stream.set_source(Some(source.clone()));
        if !listeners.is_empty() && !source.is_completed() {
            let leaf = source.leaf();
            for listener in listeners.drain(..) {
                listener.bind_pending(&leaf);
            }
        }
        stream.bind_chunk_source();
        stream.cell.changes.notify();
        // A dormant frame-only reader must rebind to the followed source
        // even when that source has not completed yet.
        if let Some(changes) = stream.cell.frame_changes.get() {
            changes.notify();
        }
        deliver_frames(listeners);
        true
    }
}

/// A type-erased [`ImageProvider`], so widgets can hold any provider and
/// compare a new one with the previous one. Two erased providers are equal
/// when they hold the same provider type with equal values.
#[derive(Clone)]
pub struct AnyImageProvider {
    provider: Rc<dyn Any>,
    eq: fn(&dyn Any, &dyn Any) -> bool,
    configuration_key_eq: fn(&dyn Any, &ImageConfiguration, &ImageConfiguration) -> bool,
    hash_identity: fn(&dyn Any, &mut dyn Hasher),
    resolve: fn(&dyn Any, &ImageConfiguration, Option<ImageResizeOptions>) -> ImageStream,
    load: fn(
        &dyn Any,
        &ImageConfiguration,
        Option<ImageResizeOptions>,
    ) -> Result<ImageHandle, ImageError>,
    cached: fn(&dyn Any, &ImageConfiguration, Option<ImageResizeOptions>) -> Option<ImageStream>,
    retain_resolved: fn(&dyn Any, &ImageConfiguration, &ImageHandle),
    debug: fn(&dyn Any, &mut fmt::Formatter<'_>) -> fmt::Result,
}

fn eq_erased<P: ImageProvider + 'static>(left: &dyn Any, right: &dyn Any) -> bool {
    match (left.downcast_ref::<P>(), right.downcast_ref::<P>()) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

fn configuration_key_eq_erased<P: ImageProvider + 'static>(
    provider: &dyn Any,
    first: &ImageConfiguration,
    second: &ImageConfiguration,
) -> bool {
    provider
        .downcast_ref::<P>()
        .is_some_and(|provider| provider.configuration_key_eq(first, second))
}

fn hash_erased<P: ImageProvider + 'static>(provider: &dyn Any, mut state: &mut dyn Hasher) {
    if let Some(provider) = provider.downcast_ref::<P>() {
        provider.hash_identity(&mut state);
    }
}

fn resolve_erased<P: ImageProvider + 'static>(
    provider: &dyn Any,
    configuration: &ImageConfiguration,
    resize: Option<ImageResizeOptions>,
) -> ImageStream {
    provider.downcast_ref::<P>().map_or_else(
        || ImageStream::failed(ImageError::Io("image provider type mismatch".into())),
        |provider| match resize {
            Some(options) => provider.resolve_resized(configuration, options),
            None => provider.resolve(configuration),
        },
    )
}

fn load_erased<P: ImageProvider + 'static>(
    provider: &dyn Any,
    configuration: &ImageConfiguration,
    resize: Option<ImageResizeOptions>,
) -> Result<ImageHandle, ImageError> {
    provider.downcast_ref::<P>().map_or_else(
        || Err(ImageError::Io("image provider type mismatch".into())),
        |provider| match resize {
            Some(options) => provider.load_resized(configuration, options),
            None => provider.load_with(configuration),
        },
    )
}

fn cached_erased<P: ImageProvider + 'static>(
    provider: &dyn Any,
    configuration: &ImageConfiguration,
    resize: Option<ImageResizeOptions>,
) -> Option<ImageStream> {
    provider
        .downcast_ref::<P>()?
        .resolve_cached(configuration, resize)
}

fn retain_resolved_erased<P: ImageProvider + 'static>(
    provider: &dyn Any,
    configuration: &ImageConfiguration,
    image: &ImageHandle,
) {
    if let Some(provider) = provider.downcast_ref::<P>() {
        provider.retain_resolved_frame(configuration, image);
    }
}

fn debug_erased<P: ImageProvider + 'static>(
    provider: &dyn Any,
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    match provider.downcast_ref::<P>() {
        Some(provider) => fmt::Debug::fmt(provider, formatter),
        None => formatter.write_str("AnyImageProvider(..)"),
    }
}

impl AnyImageProvider {
    /// Erases `provider`.
    #[must_use]
    pub fn new<P: ImageProvider + 'static>(provider: P) -> Self {
        Self {
            provider: Rc::new(provider),
            eq: eq_erased::<P>,
            configuration_key_eq: configuration_key_eq_erased::<P>,
            hash_identity: hash_erased::<P>,
            resolve: resolve_erased::<P>,
            load: load_erased::<P>,
            cached: cached_erased::<P>,
            retain_resolved: retain_resolved_erased::<P>,
            debug: debug_erased::<P>,
        }
    }

    /// Whether these configurations resolve to the same provider key.
    #[must_use]
    pub fn configuration_key_eq(
        &self,
        first: &ImageConfiguration,
        second: &ImageConfiguration,
    ) -> bool {
        first == second || (self.configuration_key_eq)(&*self.provider, first, second)
    }

    /// Returns shared bytes when this is a memory provider whose WebP
    /// header declares animation. Decoding and validation are deferred.
    #[doc(hidden)]
    #[must_use]
    pub fn animated_memory_webp(&self) -> Option<std::sync::Arc<[u8]>> {
        let bytes = self.provider.downcast_ref::<crate::MemoryImage>()?.bytes();
        (bytes.get(..4) == Some(b"RIFF")
            && bytes.get(8..16) == Some(b"WEBPVP8X")
            && bytes.get(20).is_some_and(|flags| flags & 2 != 0))
        .then(|| bytes.clone())
    }

    /// Encoded memory bytes that may require the retained animation loader.
    #[doc(hidden)]
    #[must_use]
    pub fn animated_memory_bytes(&self) -> Option<std::sync::Arc<[u8]>> {
        self.animated_memory_webp().or_else(|| {
            let bytes = self.provider.downcast_ref::<crate::MemoryImage>()?.bytes();
            crate::has_gif_signature(bytes).then(|| bytes.clone())
        })
    }

    /// Resolves the provider for `configuration` (Flutter
    /// `ImageProvider.resolve`).
    #[must_use]
    pub fn resolve(&self, configuration: &ImageConfiguration) -> ImageStream {
        (self.resolve)(&*self.provider, configuration, None)
    }

    /// Loads the provider synchronously for `configuration` (its
    /// [`ImageProvider::load_with`]).
    pub fn load_with(&self, configuration: &ImageConfiguration) -> Result<ImageHandle, ImageError> {
        (self.load)(&*self.provider, configuration, None)
    }

    /// Returns a warm or already-started image without initiating a load.
    #[must_use]
    pub fn resolve_cached(&self, configuration: &ImageConfiguration) -> Option<ImageStream> {
        self.resolve_cached_with_bounds(configuration, None)
    }

    /// Retains a frame already resolved by the caller without starting a
    /// new load. A provider without a cache may ignore this request.
    pub fn retain_resolved_frame(&self, configuration: &ImageConfiguration, image: &ImageHandle) {
        (self.retain_resolved)(&*self.provider, configuration, image);
    }

    pub(crate) fn resolve_cached_with_bounds(
        &self,
        configuration: &ImageConfiguration,
        resize: Option<ImageResizeOptions>,
    ) -> Option<ImageStream> {
        (self.cached)(&*self.provider, configuration, resize)
    }

    pub(crate) fn resolve_resized(
        &self,
        configuration: &ImageConfiguration,
        options: ImageResizeOptions,
    ) -> ImageStream {
        (self.resolve)(&*self.provider, configuration, Some(options))
    }

    pub(crate) fn load_resized(
        &self,
        configuration: &ImageConfiguration,
        options: ImageResizeOptions,
    ) -> Result<ImageHandle, ImageError> {
        (self.load)(&*self.provider, configuration, Some(options))
    }

    /// The provider, when it has type `P`.
    #[must_use]
    pub fn downcast_ref<P: ImageProvider + 'static>(&self) -> Option<&P> {
        self.provider.downcast_ref::<P>()
    }
}

impl PartialEq for AnyImageProvider {
    fn eq(&self, other: &Self) -> bool {
        (*self.provider).type_id() == (*other.provider).type_id()
            && (self.eq)(&*self.provider, &*other.provider)
    }
}

// Erased equality compares providers of one type with their own `Eq`.
impl Eq for AnyImageProvider {}

impl Hash for AnyImageProvider {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.provider.as_ref().type_id().hash(state);
        (self.hash_identity)(self.provider.as_ref(), state);
    }
}

impl fmt::Debug for AnyImageProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        (self.debug)(&*self.provider, formatter)
    }
}
