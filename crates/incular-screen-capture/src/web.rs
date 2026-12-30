//! `getDisplayMedia`. What the user chooses plays in a video element that is
//! not on the page, and the renderer copies each new frame of it.

use crate::{
    CaptureOptions, ScreenCapture, ScreenCaptureCapabilities, ScreenCaptureRequest, output::Output,
};
use incular_platform::{CapabilitySupport, device::DeviceError, permissions::Permission};
use incular_video::VideoFrame;
use js_sys::{Function, Object, Promise, Reflect};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{DomException, HtmlVideoElement, MediaDevices, MediaStream, MediaStreamTrack};

/// What the page finds in its browser. Browsers on phones have no
/// `getDisplayMedia`, mostly, and hide it from pages that are not served
/// securely.
pub(crate) fn capabilities() -> ScreenCaptureCapabilities {
    let devices = devices();
    let start = CapabilitySupport::from_supported(devices.is_ok());
    ScreenCaptureCapabilities {
        start,
        other_apps: start,
        system_dialog: start,
        choose_display: CapabilitySupport::Unsupported,
        hide_pointer: CapabilitySupport::from_supported(
            devices.is_ok_and(|devices| can_hide_pointer(&devices)),
        ),
    }
}

thread_local! {
    /// The running captures. The app's handles, which may be on any thread as
    /// far as Rust knows, only have their numbers.
    static RUNNING: RefCell<HashMap<u64, Rc<Playing>>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn answer(request: ScreenCaptureRequest) {
    match request {
        ScreenCaptureRequest::Displays { reply } => reply.send(Err(DeviceError::Unsupported)),
        ScreenCaptureRequest::Start { options, reply } => {
            // Before anything waits: the dialog opens only while the page
            // handles a click.
            match ask(&options) {
                Ok(chosen) => spawn_local(async move { reply.send(start(chosen).await) }),
                Err(error) => reply.send(Err(error)),
            }
        }
    }
}

fn devices() -> Result<MediaDevices, DeviceError> {
    let window = web_sys::window().ok_or(DeviceError::Unsupported)?;
    let devices = Reflect::get(&window.navigator(), &"mediaDevices".into());
    devices
        .ok()
        .and_then(|devices| devices.dyn_into::<MediaDevices>().ok())
        .filter(|devices| function(devices, "getDisplayMedia").is_some())
        .ok_or(DeviceError::Unsupported)
}

fn function(of: &JsValue, name: &str) -> Option<Function> {
    Reflect::get(of, &name.into()).ok()?.dyn_into().ok()
}

fn can_hide_pointer(devices: &MediaDevices) -> bool {
    function(devices, "getSupportedConstraints")
        .and_then(|supported| supported.call0(devices).ok())
        .and_then(|supported| Reflect::get(&supported, &"cursor".into()).ok())
        .is_some_and(|cursor| cursor.is_truthy())
}

/// An object with these properties.
fn object<const N: usize>(properties: [(&str, JsValue); N]) -> Object {
    let object = Object::new();
    for (name, value) in properties {
        set(&object, name, &value);
    }
    object
}

fn set(object: &Object, name: &str, value: &JsValue) {
    // Fails only for objects that are frozen.
    let _ = Reflect::set(object, &name.into(), value);
}

/// Opens the browser's dialog.
fn ask(options: &CaptureOptions) -> Result<Promise<MediaStream>, DeviceError> {
    let devices = devices()?;
    if options.display.is_some() || !(options.has_pointer || can_hide_pointer(&devices)) {
        return Err(DeviceError::Unsupported);
    }
    let pointer = if options.has_pointer {
        "always"
    } else {
        "never"
    };
    let video = object([
        ("cursor", pointer.into()),
        (
            "frameRate",
            object([("max", options.frame_rate.into())]).into(),
        ),
    ]);
    let constraints = object([("video", video.into())]);
    if let Some(controller) = stay_here() {
        set(&constraints, "controller", &controller);
    }
    devices
        .get_display_media_with_constraints(constraints.unchecked_ref())
        .map(|chosen| chosen.unchecked_into())
        .map_err(|error| device_error(&error))
}

/// Chromium would leave the page for the tab that the user shares, and stop
/// drawing what the page shows of it.
fn stay_here() -> Option<JsValue> {
    let class = function(&js_sys::global(), "CaptureController")?;
    let controller = Reflect::construct(&class, &js_sys::Array::new()).ok()?;
    function(&controller, "setFocusBehavior")?
        .call1(&controller, &"no-focus-change".into())
        .ok()?;
    Some(controller)
}

fn device_error(error: &JsValue) -> DeviceError {
    let (name, message) = match error.dyn_ref::<DomException>() {
        Some(error) => (error.name(), error.message()),
        None => match error.dyn_ref::<js_sys::Error>() {
            Some(error) => (error.name().into(), error.message().into()),
            None => (String::new(), format!("{error:?}")),
        },
    };
    match &*name {
        // Safari has a name of its own for it.
        "InvalidStateError" | "InvalidAccessError" => DeviceError::NeedsUserGesture,
        "NotFoundError" => DeviceError::Unavailable,
        "NotReadableError" | "AbortError" => DeviceError::Busy,
        "SecurityError" => DeviceError::Unsupported,
        _ => DeviceError::Platform { code: 0, message },
    }
}

/// `None` for a dialog that the user closed. Browsers give the same name to
/// what forbids the dialog, and only their text tells it apart.
fn refusal(error: &JsValue) -> Result<Option<ScreenCapture>, DeviceError> {
    let Some(exception) = error.dyn_ref::<DomException>() else {
        return Err(device_error(error));
    };
    if exception.name() != "NotAllowedError" {
        return Err(device_error(error));
    }
    let message = exception.message().to_lowercase();
    if message.contains("by system") {
        return Err(DeviceError::PermissionDenied {
            permission: Permission::ScreenCapture,
            can_ask_again: false,
        });
    }
    if message.contains("permissions policy") {
        return Err(DeviceError::Unsupported);
    }
    Ok(None)
}

/// A stream that is stopped with this.
struct Stream(MediaStream);

impl Drop for Stream {
    fn drop(&mut self) {
        for track in self.0.get_tracks().iter() {
            track.unchecked_into::<MediaStreamTrack>().stop();
        }
    }
}

struct Playing {
    element: HtmlVideoElement,
    track: MediaStreamTrack,
    output: Output,
    /// Called for each frame.
    on_frame: RefCell<Option<Closure<dyn FnMut()>>>,
    on_end: RefCell<Option<Closure<dyn FnMut()>>>,
    _stream: Stream,
}

impl Drop for Playing {
    fn drop(&mut self) {
        self.track.set_onended(None);
        self.element.set_src_object(None);
    }
}

async fn start(chosen: Promise<MediaStream>) -> Result<Option<ScreenCapture>, DeviceError> {
    let stream = match JsFuture::from(chosen).await {
        Ok(stream) => Stream(stream),
        Err(error) => return refusal(&error),
    };
    let track: MediaStreamTrack = stream
        .0
        .get_video_tracks()
        .get(0)
        .dyn_into()
        .map_err(|_| DeviceError::Unavailable)?;
    let element: HtmlVideoElement = web_sys::window()
        .and_then(|window| window.document())
        .ok_or(DeviceError::Unavailable)?
        .create_element("video")
        .map_err(|error| device_error(&error))?
        .unchecked_into();
    element.set_muted(true);
    // Phones would play it in full screen otherwise.
    let _ = element.set_attribute("playsinline", "");
    element.set_src_object(Some(&stream.0));
    // Plays once there is a first frame, and then the size is known.
    let plays = element.play().map_err(|error| device_error(&error))?;
    let played = JsFuture::from(plays).await;
    if track.ready_state() == web_sys::MediaStreamTrackState::Ended {
        // The user stopped it already.
        return Ok(None);
    }
    played.map_err(|error| device_error(&error))?;

    let output = Output::new();
    let playing = Rc::new(Playing {
        element,
        track,
        output: output.clone(),
        on_frame: RefCell::default(),
        on_end: RefCell::default(),
        _stream: stream,
    });
    playing.listen();
    let id = NEXT.replace(NEXT.get() + 1);
    RUNNING.with_borrow_mut(|running| running.insert(id, playing));
    Ok(Some(ScreenCapture::new(output, Close(id))))
}

/// Stops the capture when the app drops it.
struct Close(u64);

impl Drop for Close {
    fn drop(&mut self) {
        let playing = RUNNING.with_borrow_mut(|running| running.remove(&self.0));
        drop(playing);
    }
}

impl Playing {
    fn listen(self: &Rc<Self>) {
        let on = |act: fn(&Self)| {
            let playing: Weak<Self> = Rc::downgrade(self);
            Closure::new(move || {
                // Kept through the call, and this closure with it.
                if let Some(playing) = playing.upgrade() {
                    act(&playing);
                }
            })
        };
        // The user pressed the browser's button, or closed the window.
        let on_end: Closure<dyn FnMut()> = on(|playing| playing.output.close());
        self.track
            .set_onended(Some(on_end.as_ref().unchecked_ref()));
        *self.on_end.borrow_mut() = Some(on_end);
        *self.on_frame.borrow_mut() = Some(on(|playing| {
            playing.show();
            playing.await_frame();
        }));
        // On a screen where nothing moves there may be no other.
        self.show();
        self.await_frame();
    }

    /// `web-sys` has no name for this yet.
    fn await_frame(&self) {
        let request = function(&self.element, "requestVideoFrameCallback");
        match (request, &*self.on_frame.borrow()) {
            (Some(request), Some(on_frame)) => {
                let _ = request.call1(&self.element, on_frame.as_ref());
            }
            _ => tracing::warn!("this browser does not tell of a capture's frames"),
        }
    }

    fn show(&self) {
        if let Some(frame) = VideoFrame::from_video_element(self.element.clone()) {
            self.output.show(frame);
        }
    }
}
