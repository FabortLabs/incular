use std::{
    cell::{Cell, RefCell},
    fmt,
    hash::{Hash, Hasher},
    rc::{Rc, Weak},
};

use crate::{
    ImageChunkEvent, ImageChunkSubscription, ImageError, ImageFrameSubscription, ImageInfo,
    ImagePlayback, ImagePlaybackSubscription, ImageStream,
};

pub type ImageListener = Rc<dyn Fn(ImageInfo, bool)>;
pub type ImageChunkListener = Rc<dyn Fn(ImageChunkEvent)>;
/// Receives a failure and, when its reporter supplied one, the stack trace.
pub type ImageErrorListener = Rc<dyn Fn(ImageError, Option<Rc<str>>)>;

/// A reusable group of image, chunk and error handlers.
///
/// Listener identity is the identity of each shared callback allocation,
/// not the values captured by closures. Clone the descriptor or its
/// callback references to keep that identity.
#[derive(Clone)]
pub struct ImageStreamListener {
    on_image: ImageListener,
    on_chunk: Option<ImageChunkListener>,
    on_error: Option<ImageErrorListener>,
    report_errors: bool,
}

impl ImageStreamListener {
    #[must_use]
    pub fn new(on_image: ImageListener) -> Self {
        Self {
            on_image,
            on_chunk: None,
            on_error: None,
            report_errors: true,
        }
    }

    #[must_use]
    pub fn on_chunk(mut self, handler: ImageChunkListener) -> Self {
        self.on_chunk = Some(handler);
        self
    }

    #[must_use]
    pub fn on_error(mut self, handler: ImageErrorListener) -> Self {
        self.on_error = Some(handler);
        self
    }

    /// Whether unhandled failures may be reported after this listener
    /// is removed. Registering a listener with this disabled suppresses
    /// the completer's unhandled-error report permanently, without
    /// suppressing delivery to active error callbacks.
    #[must_use]
    pub const fn report_errors(mut self, report: bool) -> Self {
        self.report_errors = report;
        self
    }
}

fn address<T: ?Sized>(callback: &Rc<T>) -> *const () {
    Rc::as_ptr(callback).cast()
}

impl PartialEq for ImageStreamListener {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.on_image, &other.on_image)
            && self.on_chunk.as_ref().map(address) == other.on_chunk.as_ref().map(address)
            && self.on_error.as_ref().map(address) == other.on_error.as_ref().map(address)
            && self.report_errors == other.report_errors
    }
}

impl Eq for ImageStreamListener {}

impl Hash for ImageStreamListener {
    fn hash<H: Hasher>(&self, state: &mut H) {
        address(&self.on_image).hash(state);
        self.on_chunk.as_ref().map(address).hash(state);
        self.on_error.as_ref().map(address).hash(state);
        self.report_errors.hash(state);
    }
}

impl fmt::Debug for ImageStreamListener {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ImageStreamListener")
            .field("has_chunk_handler", &self.on_chunk.is_some())
            .field("has_error_handler", &self.on_error.is_some())
            .field("report_errors", &self.report_errors)
            .finish_non_exhaustive()
    }
}

struct Registrations {
    descriptor: ImageStreamListener,
    frame: Option<ImageFrameSubscription>,
    _chunks: Option<ImageChunkSubscription>,
    _live: crate::stream::ImageStreamLiveUse,
}

struct ListenerGroup(RefCell<Option<Registrations>>);

#[derive(Default)]
pub(crate) struct ListenerGroups {
    groups: RefCell<Vec<Weak<ListenerGroup>>>,
    next_sweep: Cell<usize>,
}

impl ListenerGroups {
    fn insert(&self, group: &Rc<ListenerGroup>) {
        let mut groups = self.groups.borrow_mut();
        if groups.len() >= self.next_sweep.get() {
            groups.retain(|entry| entry.strong_count() != 0);
            self.next_sweep.set(groups.len().saturating_mul(2).max(16));
        }
        groups.push(Rc::downgrade(group));
    }

    fn take_first(&self, descriptor: &ImageStreamListener) -> Option<Rc<ListenerGroup>> {
        let mut groups = self.groups.borrow_mut();
        let mut matched = None;
        groups.retain(|entry| {
            let Some(group) = entry.upgrade() else {
                return false;
            };
            if matched.is_none()
                && group
                    .0
                    .borrow()
                    .as_ref()
                    .is_some_and(|active| active.descriptor.eq(descriptor))
            {
                matched = Some(group);
                false
            } else {
                true
            }
        });
        matched
    }
}

/// Holds the frame and progress registrations for one stream listener.
#[must_use = "keep the subscription while the image is being resolved"]
pub struct ImageStreamSubscription {
    _group: Rc<ListenerGroup>,
}

impl ImageStream {
    /// Registers the handlers for one provider resolution. A previously
    /// ready frame is delivered synchronously; progress is never replayed.
    /// An error without an error handler is still available in stream state.
    /// Separate registrations of the same descriptor each receive a result.
    pub fn listen(&self, listener: ImageStreamListener) -> ImageStreamSubscription {
        let ImageStreamListener {
            on_image,
            on_chunk,
            on_error,
            report_errors,
        } = listener.clone();
        if !report_errors {
            self.suppress_unhandled_errors();
        }
        let live = self.retain_listener_group();
        let handles_error = on_error.is_some();
        let chunks = on_chunk.map(|handle| self.listen_chunks(move |event| handle(event)));
        let group = Rc::new(ListenerGroup(RefCell::new(Some(Registrations {
            descriptor: listener,
            frame: None,
            _chunks: chunks,
            _live: live,
        }))));
        // Register before attaching the frame callback. An already-resolved
        // stream calls it now, and the callback can remove itself by tuple.
        self.listener_groups().insert(&group);
        let source = self.clone();
        let frame =
            self.listen_frame_with_error_handler(handles_error, move |result, synchronous| {
                match result {
                    Ok(image) => {
                        let scale = image.scale();
                        let mut info = ImageInfo::new(image).with_scale(scale);
                        if let Some(label) = source.debug_label() {
                            info = info.with_debug_label(label);
                        }
                        on_image(info, synchronous);
                    }
                    Err(error) => {
                        if let Some(handle) = on_error {
                            handle(error, source.error_stack());
                        }
                    }
                }
            });
        if let Some(active) = group.0.borrow_mut().as_mut() {
            active.frame = Some(frame);
        }
        ImageStreamSubscription { _group: group }
    }

    /// Removes only the earliest active registration with the same
    /// callbacks and error-reporting policy. Registrations captured in an
    /// event already in progress still receive that event.
    pub fn remove_listener(&self, listener: &ImageStreamListener) -> bool {
        let Some(group) = self.listener_groups().take_first(listener) else {
            return false;
        };
        // User callback captures can drop other listeners when destroyed.
        // Release them outside the registry and group borrows.
        let registration = group.0.borrow_mut().take();
        drop(registration);
        true
    }
}

impl ImagePlayback {
    /// Registers one group for both animated frame delivery and live
    /// progress reports. Keep the returned token while observing.
    pub fn listen_group(&self, listener: ImageStreamListener) -> Option<ImagePlaybackSubscription> {
        let ImageStreamListener {
            on_image,
            on_chunk,
            on_error,
            report_errors,
        } = listener;
        let handles_error = on_error.is_some();
        self.listen_with_chunks(
            move |result, synchronous| match result {
                Ok(image) => on_image(image, synchronous),
                Err(error) => {
                    if let Some(handle) = &on_error {
                        handle(error, None);
                    }
                }
            },
            on_chunk,
            handles_error,
            report_errors,
        )
    }
}
