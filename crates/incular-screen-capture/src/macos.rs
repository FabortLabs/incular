//! ScreenCaptureKit. The user chooses in its dialog from macOS 14 on; before
//! that, and for a display that the app names, the app needs the permission to
//! capture the screen.

#[path = "macos/hidden_windows.rs"]
mod hidden_windows;
#[path = "macos/sck.rs"]
mod sck;

use crate::{
    CaptureOptions, DisplayInfo, ScreenCapture, ScreenCaptureCapabilities, ScreenCaptureRequest,
    output::Output,
};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use incular_platform::{
    CapabilitySupport, PhysicalSize,
    device::{DeviceError, DeviceReply, on_ui_thread, post_to_ui_thread, spawn},
    permissions::{self, Permission},
};
use incular_video::VideoFrame;
use objc2::{
    AnyThread, DefinedClass as _, MainThreadMarker, Message as _, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::NSScreen;
use objc2_core_graphics::kCGColorSpaceSRGB;
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString};
use sck::{
    FrameKeys, SCContentFilter, SCContentSharingPicker, SCContentSharingPickerConfiguration,
    SCContentSharingPickerObserver, SCStream, SCStreamConfiguration, SCStreamDelegate,
    SCStreamOutput, SCStreamOutputType,
};
use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

type Reply = DeviceReply<Option<ScreenCapture>>;

/// Buffers of a stream: a texture and the GPU keep three, an app that looks at
/// frames one, and the system fills the others. It allows eight.
const BUFFERS: isize = 6;

pub(crate) fn capabilities() -> ScreenCaptureCapabilities {
    let is_there = CapabilitySupport::from_supported(sck::load().is_some());
    ScreenCaptureCapabilities {
        start: is_there,
        other_apps: is_there,
        system_dialog: CapabilitySupport::from_supported(sck::has_picker()),
        choose_display: is_there,
        hide_pointer: is_there,
    }
}

pub(crate) fn answer(request: ScreenCaptureRequest) {
    let Some(keys) = sck::load() else {
        return request.fail(DeviceError::Unsupported);
    };
    match request {
        ScreenCaptureRequest::Displays { reply } => {
            post_to_ui_thread(move || reply.send(displays()));
        }
        ScreenCaptureRequest::Start { options, reply } => {
            if options.display.is_none() && sck::has_picker() {
                post_to_ui_thread(move || choose(options, keys, reply));
            } else {
                // The future only says when the work ended.
                drop(spawn(async move {
                    match named_display(&options).await {
                        Ok((display, hidden)) => {
                            capture_display(display, hidden, options, keys, reply);
                        }
                        Err(error) => reply.send(Err(error)),
                    }
                    Ok(())
                }));
            }
        }
    }
}

fn platform_error(error: &NSError) -> DeviceError {
    match error.code() {
        sck::error::USER_DECLINED => DeviceError::PermissionDenied {
            permission: Permission::ScreenCapture,
            can_ask_again: false,
        },
        code => DeviceError::Platform {
            code: code as i64,
            message: error.localizedDescription().to_string(),
        },
    }
}

/// Something of ScreenCaptureKit on its way to another thread.
struct Sent<T>(T);

// SAFETY: only wraps filters, streams and their configurations, which
// ScreenCaptureKit itself hands from queue to queue. None belongs to a thread.
unsafe impl<T> Send for Sent<T> {}
// SAFETY: as above.
unsafe impl<T> Sync for Sent<T> {}

/// The one with the menu bar comes first. Main thread.
fn displays() -> Result<Vec<DisplayInfo>, DeviceError> {
    let main_thread = MainThreadMarker::new().ok_or(DeviceError::Unavailable)?;
    let screens = NSScreen::screens(main_thread);
    Ok(screens
        .iter()
        .filter_map(|screen| {
            let id = screen
                .deviceDescription()
                .objectForKey(&*NSString::from_str("NSScreenNumber"))?
                .downcast::<NSNumber>()
                .ok()?
                .unsignedIntValue();
            let (points, scale) = (screen.frame().size, screen.backingScaleFactor());
            let size = pixels(points.width, points.height, scale)?;
            let name = screen.localizedName().to_string();
            Some(DisplayInfo::new(id.to_string(), name, size))
        })
        .collect())
}

/// The whole pixels of an area in points. `None` for an empty one.
fn pixels(width: f64, height: f64, scale: f64) -> Option<PhysicalSize> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "lengths of pictures; the cast saturates"
    )]
    let side = |points: f64| (points * scale).round() as u32;
    let size = PhysicalSize::new(side(width), side(height));
    (!size.is_zero()).then_some(size)
}

/// The display of the options, or the main one, once the app may capture it,
/// and the windows that the app hides.
async fn named_display(options: &CaptureOptions) -> Result<(DisplayInfo, Vec<u32>), DeviceError> {
    let id = options.display.clone();
    let display = on_ui_thread(move || {
        let mut displays = displays()?.into_iter();
        match id {
            Some(id) => displays.find(|display| display.id() == id),
            None => displays.next(),
        }
        .ok_or(DeviceError::Unavailable)
    })
    .await?;
    permissions::request(Permission::ScreenCapture)
        .await?
        .require(Permission::ScreenCapture)?;
    let hidden = on_ui_thread(|| Ok(hidden_windows::list())).await?;
    Ok((display, hidden))
}

/// Captures the display without the app's `hidden` windows.
fn capture_display(
    display: DisplayInfo,
    hidden: Vec<u32>,
    options: CaptureOptions,
    keys: &'static FrameKeys,
    reply: Reply,
) {
    let id = display.id().to_owned();
    hidden_windows::filter(id, hidden.clone(), move |filter| match filter {
        Ok(filter) => {
            let source = Source::Display {
                id: display.id().to_owned(),
                hidden,
            };
            start(&filter, display.size(), &options, keys, source, reply);
        }
        Err(error) => reply.send(Err(error)),
    });
}

/// Where the pictures of a stream come from.
enum Source {
    /// The user chose it, so what it shows is the user's doing.
    Chosen(PickerUse),
    Display {
        id: String,
        hidden: Vec<u32>,
    },
}

/// The system's dialog, while it is open. There is one for the whole app.
struct Dialog {
    observer: Retained<Observer>,
    options: CaptureOptions,
    keys: &'static FrameKeys,
    reply: Reply,
    /// Keeps the picker in use.
    active: PickerUse,
}

thread_local! {
    static DIALOG: RefCell<Option<Dialog>> = const { RefCell::new(None) };
    /// The dialog and the captures that came from it.
    static PICKER_USES: Cell<usize> = const { Cell::new(0) };
}

/// The picker is active, which shows its item in the menu bar, for as long as
/// one of these lives.
struct PickerUse;

impl PickerUse {
    /// Main thread.
    fn new() -> Self {
        PICKER_USES.set(PICKER_USES.get() + 1);
        // SAFETY: called on the main thread.
        unsafe { SCContentSharingPicker::sharedPicker().setActive(true) };
        Self
    }
}

impl Drop for PickerUse {
    fn drop(&mut self) {
        post_to_ui_thread(|| {
            let uses = PICKER_USES.get().saturating_sub(1);
            PICKER_USES.set(uses);
            if uses == 0 {
                // SAFETY: as above.
                unsafe { SCContentSharingPicker::sharedPicker().setActive(false) };
            }
        });
    }
}

/// Opens the system's dialog. Main thread.
fn choose(options: CaptureOptions, keys: &'static FrameKeys, reply: Reply) {
    let is_waited_for =
        DIALOG.with_borrow(|open| open.as_ref().is_some_and(|open| !open.reply.is_abandoned()));
    if is_waited_for {
        return reply.send(Err(DeviceError::Busy));
    }
    finish_dialog();
    let observer = Observer::new();
    let dialog = Dialog {
        observer: observer.clone(),
        options,
        keys,
        reply,
        active: PickerUse::new(),
    };
    // First, because the picker may answer at once.
    DIALOG.set(Some(dialog));
    // SAFETY: calls on the main thread with live objects.
    unsafe {
        let configuration = SCContentSharingPickerConfiguration::new();
        configuration.setAllowedPickerModes(sck::PICKER_MODES);
        // Otherwise the user could choose anew, and nothing would happen.
        configuration.setAllowsChangingSelectedContent(false);
        let picker = SCContentSharingPicker::sharedPicker();
        picker.setDefaultConfiguration(&configuration);
        picker.addObserver(ProtocolObject::from_ref(&*observer));
        picker.present();
    }
}

/// Takes the dialog that is open, and listens to it no more. Main thread.
fn finish_dialog() -> Option<Dialog> {
    let dialog = DIALOG.take()?;
    // SAFETY: an observer that was added.
    unsafe {
        SCContentSharingPicker::sharedPicker()
            .removeObserver(ProtocolObject::from_ref(&*dialog.observer));
    }
    Some(dialog)
}

/// The user chose `filter`. Main thread.
fn capture_choice(filter: &SCContentFilter) {
    let Some(Dialog {
        options,
        keys,
        reply,
        active,
        ..
    }) = finish_dialog()
    else {
        return;
    };
    // SAFETY: plain getters, which came with the picker.
    let (area, scale) = unsafe { (filter.contentRect().size, filter.pointPixelScale()) };
    match pixels(area.width, area.height, scale.into()) {
        Some(size) => start(filter, size, &options, keys, Source::Chosen(active), reply),
        None => reply.send(Err(DeviceError::Unavailable)),
    }
}

define_class!(
    // SAFETY: `NSObject` has no rules for its subclasses, and this has no
    // `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "IncularScreenPickerObserver"]
    struct Observer;

    unsafe impl NSObjectProtocol for Observer {}

    /// It may be called on any thread. Answers for a stream are about one that
    /// runs, which the app does not offer to change.
    unsafe impl SCContentSharingPickerObserver for Observer {
        #[unsafe(method(contentSharingPicker:didCancelForStream:))]
        fn cancelled(&self, _picker: &SCContentSharingPicker, stream: Option<&SCStream>) {
            if stream.is_none() {
                post_to_ui_thread(|| {
                    if let Some(dialog) = finish_dialog() {
                        dialog.reply.send(Ok(None));
                    }
                });
            }
        }

        #[unsafe(method(contentSharingPicker:didUpdateWithFilter:forStream:))]
        fn chosen(
            &self,
            _picker: &SCContentSharingPicker,
            filter: &SCContentFilter,
            stream: Option<&SCStream>,
        ) {
            if stream.is_none() {
                let filter = Sent(filter.retain());
                post_to_ui_thread(move || {
                    let filter = filter;
                    capture_choice(&filter.0);
                });
            }
        }

        #[unsafe(method(contentSharingPickerStartDidFailWithError:))]
        fn failed(&self, error: &NSError) {
            let error = platform_error(error);
            post_to_ui_thread(move || {
                if let Some(dialog) = finish_dialog() {
                    dialog.reply.send(Err(error));
                }
            });
        }
    }
);

impl Observer {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        // SAFETY: `NSObject`'s initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// How a stream is set up, but for its size.
#[derive(Clone, Copy)]
struct Settings {
    has_pointer: bool,
    frame_rate: u32,
}

impl Settings {
    fn configuration(self, size: PhysicalSize) -> Retained<SCStreamConfiguration> {
        // SAFETY: plain setters.
        unsafe {
            let configuration = SCStreamConfiguration::new();
            configuration.setWidth(size.width as usize);
            configuration.setHeight(size.height as usize);
            configuration.setPixelFormat(sck::BGRA);
            // Otherwise the colors are those of the display, and look dull
            // wherever a picture without a profile is shown.
            configuration.setColorSpaceName(kCGColorSpaceSRGB);
            configuration.setShowsCursor(self.has_pointer);
            configuration.setQueueDepth(BUFFERS);
            let rate = i32::try_from(self.frame_rate).unwrap_or(i32::MAX);
            configuration.setMinimumFrameInterval(CMTime::new(1, rate));
            configuration
        }
    }
}

/// A stream that ends when this is dropped.
struct Running {
    stream: Sent<Retained<SCStream>>,
    /// The stream holds it weakly.
    receiver: Sent<Retained<Receiver>>,
    _active: Option<PickerUse>,
}

impl Drop for Running {
    fn drop(&mut self) {
        // The receiver and the stream know each other.
        drop(self.receiver.0.ivars().stream().take());
        // SAFETY: a stream that has started; an error says that it has ended.
        unsafe { self.stream.0.stopCaptureWithCompletionHandler(None) };
    }
}

/// Captures what `filter` shows, which is `size` large. Any thread.
fn start(
    filter: &SCContentFilter,
    size: PhysicalSize,
    options: &CaptureOptions,
    keys: &'static FrameKeys,
    source: Source,
    reply: Reply,
) {
    let output = Output::new();
    let settings = Settings {
        has_pointer: options.has_pointer,
        frame_rate: options.frame_rate,
    };
    let is_chosen = matches!(source, Source::Chosen(_));
    let receiver = Receiver::new(Ivars {
        output: output.clone(),
        keys,
        settings,
        is_chosen,
        stream: Mutex::default(),
        size: Mutex::new(size),
        is_resizing: Arc::default(),
        filters_asked: AtomicUsize::new(0),
        filters_taken: Arc::default(),
    });
    // SAFETY: an initializer with live objects.
    let stream = unsafe {
        SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            filter,
            &settings.configuration(size),
            Some(ProtocolObject::from_ref(&*receiver)),
        )
    };
    let queue = DispatchQueue::new("dev.incular.screen-capture", None);
    // SAFETY: the output may be called on any queue.
    let added = unsafe {
        stream.addStreamOutput_type_sampleHandlerQueue_error(
            ProtocolObject::from_ref(&*receiver),
            SCStreamOutputType::SCREEN,
            Some(&queue),
        )
    };
    if let Err(error) = added {
        return reply.send(Err(platform_error(&error)));
    }
    *receiver.ivars().stream() = Some(Sent(stream.clone()));
    let active = match source {
        Source::Chosen(active) => Some(active),
        Source::Display { id, hidden } => {
            let receiver = Sent(receiver.clone());
            post_to_ui_thread(move || {
                let receiver = receiver;
                hidden_windows::follow(id, hidden, &receiver.0);
            });
            None
        }
    };
    let running = Running {
        stream: Sent(stream.clone()),
        receiver: Sent(receiver),
        _active: active,
    };
    let waiting = Cell::new(Some((running, output, reply)));
    let started = RcBlock::new(move |error: *mut NSError| {
        let Some((running, output, reply)) = waiting.take() else {
            return;
        };
        // SAFETY: the system passes a live error or null.
        reply.send(match unsafe { error.as_ref() } {
            Some(error) => Err(platform_error(error)),
            None => Ok(Some(ScreenCapture::new(output, running))),
        });
    });
    // SAFETY: the block takes what the method says, and may run on any thread
    // because all it holds is `Send`.
    unsafe { stream.startCaptureWithCompletionHandler(Some(&started)) };
}

struct Ivars {
    output: Output,
    keys: &'static FrameKeys,
    settings: Settings,
    /// The user chose it, so its end is the user's doing.
    is_chosen: bool,
    /// To follow the size of a window. Empty once the app let go of it.
    stream: Mutex<Option<Sent<Retained<SCStream>>>>,
    /// The size of its pictures that was last asked for.
    size: Mutex<PhysicalSize>,
    /// The system has yet to take the last size.
    is_resizing: Arc<AtomicBool>,
    /// How often the windows that the app hides have changed, and the last
    /// change that the system has taken. Pictures in between may show one.
    filters_asked: AtomicUsize,
    filters_taken: Arc<AtomicUsize>,
}

impl Ivars {
    fn stream(&self) -> MutexGuard<'_, Option<Sent<Retained<SCStream>>>> {
        self.stream.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

define_class!(
    // SAFETY: `NSObject` has no rules for its subclasses, and this has no
    // `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "IncularScreenReceiver"]
    #[ivars = Ivars]
    struct Receiver;

    unsafe impl NSObjectProtocol for Receiver {}

    unsafe impl SCStreamOutput for Receiver {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn captured(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind == SCStreamOutputType::SCREEN {
                self.show(sample);
            }
        }
    }

    unsafe impl SCStreamDelegate for Receiver {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _stream: &SCStream, error: &NSError) {
            let Ivars {
                output, is_chosen, ..
            } = self.ivars();
            match error.code() {
                sck::error::USER_STOPPED => output.close(),
                // The window was closed.
                sck::error::NO_CAPTURE_SOURCE if *is_chosen => output.close(),
                sck::error::NO_CAPTURE_SOURCE | sck::error::SYSTEM_STOPPED => {
                    output.fail(DeviceError::Unavailable);
                }
                _ => output.fail(platform_error(error)),
            }
        }
    }
);

/// What a frame says of its content.
struct Content {
    /// Where it lies in the picture, in pixels.
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    /// Its size without the system's scaling, if that is known.
    real: Option<PhysicalSize>,
}

fn number(from: &NSDictionary<NSString, AnyObject>, key: &NSString) -> Option<f64> {
    let value = from.objectForKey(key)?.downcast::<NSNumber>().ok()?;
    Some(value.doubleValue())
}

impl Receiver {
    fn new(ivars: Ivars) -> Retained<Self> {
        let this = Self::alloc().set_ivars(ivars);
        // SAFETY: `NSObject`'s initializer.
        unsafe { msg_send![super(this), init] }
    }

    fn show(&self, sample: &CMSampleBuffer) {
        let Ivars {
            output,
            keys,
            filters_asked,
            filters_taken,
            ..
        } = self.ivars();
        if filters_taken.load(Ordering::Acquire) != filters_asked.load(Ordering::Acquire) {
            return;
        }
        // SAFETY: a plain getter of a buffer that lives through this call.
        let Some(about) = (unsafe { sample.sample_attachments_array(false) }) else {
            return;
        };
        // SAFETY: a `CFArray` is an `NSArray`, and Core Media documents these
        // as dictionaries. ScreenCaptureKit's keys are strings.
        let about: &NSArray<NSDictionary<NSString, AnyObject>> =
            unsafe { &*std::ptr::from_ref(&*about).cast() };
        let Some(about) = about.firstObject() else {
            return;
        };
        // The others only say that nothing changed, or have no picture yet.
        #[expect(clippy::cast_precision_loss, reason = "a small number")]
        if number(&about, keys.status) != Some(sck::COMPLETE as f64) {
            return;
        }
        // SAFETY: plain getters, as above.
        let (picture, time) = unsafe { (sample.image_buffer(), sample.presentation_time_stamp()) };
        let Some(picture) = picture else {
            return;
        };
        // SAFETY: a plain conversion.
        let seconds = unsafe { time.seconds() };
        let frame = VideoFrame::from_pixel_buffer(picture)
            .with_timestamp(Duration::try_from_secs_f64(seconds).unwrap_or_default());
        let content = self.content(&about);
        let frame = match &content {
            Some(content) => cropped(frame, content),
            None => frame,
        };
        output.show(frame);
        if let Some(size) = content.and_then(|content| content.real) {
            self.resize(size);
        }
    }

    fn content(&self, about: &NSDictionary<NSString, AnyObject>) -> Option<Content> {
        let keys = self.ivars().keys;
        let area = about.objectForKey(keys.content_rect)?;
        let area = area.downcast::<NSDictionary>().ok()?;
        // SAFETY: `CGRectCreateDictionaryRepresentation` made it, with strings
        // for keys.
        let area: &NSDictionary<NSString, AnyObject> =
            unsafe { &*std::ptr::from_ref(&*area).cast() };
        let side = |name| number(area, &NSString::from_str(name));
        let (width, height) = (side("Width")?, side("Height")?);
        let pixels_in_point = number(about, keys.scale_factor)?;
        let scale = number(about, keys.content_scale).filter(|scale| *scale > 0.);
        Some(Content {
            x: side("X")? * pixels_in_point,
            y: side("Y")? * pixels_in_point,
            width: width * pixels_in_point,
            height: height * pixels_in_point,
            real: scale.and_then(|scale| pixels(width, height, pixels_in_point / scale)),
        })
    }

    /// Asks for pictures as large as a window that the user has resized. The
    /// frames until then are scaled down or have a border, which is cropped.
    fn resize(&self, wanted: PhysicalSize) {
        let ivars = self.ivars();
        let mut size = ivars.size.lock().unwrap_or_else(PoisonError::into_inner);
        if *size == wanted || ivars.is_resizing.swap(true, Ordering::Relaxed) {
            return;
        }
        *size = wanted;
        drop(size);
        let stream = ivars.stream().as_ref().map(|stream| stream.0.clone());
        let Some(stream) = stream else {
            return;
        };
        let is_resizing = ivars.is_resizing.clone();
        let done = RcBlock::new(move |_: *mut NSError| is_resizing.store(false, Ordering::Relaxed));
        // SAFETY: the block may run on any thread.
        unsafe {
            stream.updateConfiguration_completionHandler(
                &ivars.settings.configuration(wanted),
                Some(&done),
            );
        }
    }
}

/// Leaves only the content of a picture.
fn cropped(frame: VideoFrame, content: &Content) -> VideoFrame {
    let stored = frame.stored_size();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "places in a picture; the cast saturates"
    )]
    let place = |at: f64, most: u32| (at.round() as u32).min(most);
    let (x, y) = (
        place(content.x, stored.width),
        place(content.y, stored.height),
    );
    let right = place(content.x + content.width, stored.width);
    let bottom = place(content.y + content.height, stored.height);
    let size = PhysicalSize::new(right.saturating_sub(x), bottom.saturating_sub(y));
    // An empty area is no crop.
    frame.clone().with_crop(x, y, size).unwrap_or(frame)
}
