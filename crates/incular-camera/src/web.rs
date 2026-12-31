//! `getUserMedia`. The camera plays in a video element that is not on the page,
//! and the renderer copies each new frame of it.

use crate::{
    Camera, CameraCapabilities, CameraInfo, CameraOptions, CameraRequest, Facing, Photo,
    handle::{Command, Control, Opened},
    output::Output,
};
use incular_platform::{
    CapabilitySupport::{Supported, Unsupported},
    PhysicalSize,
    device::DeviceError,
    permissions::{self, Permission},
};
use incular_video::VideoFrame;
use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Blob, CanvasRenderingContext2d, Document, DomException, HtmlCanvasElement, HtmlVideoElement,
    MediaDeviceInfo, MediaDeviceKind, MediaDevices, MediaStream, MediaStreamConstraints,
    MediaStreamTrack, MediaStreamTrackState,
};

pub(crate) const CAPABILITIES: CameraCapabilities = CameraCapabilities {
    open: Supported,
    torch: Supported,
    full_size_photos: Unsupported,
};

thread_local! {
    /// The open cameras. The app's handles, which may be on any thread as far
    /// as Rust knows, only have their numbers.
    static OPEN: RefCell<HashMap<u64, Rc<Playing>>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn answer(request: CameraRequest) {
    // `open` calls the browser before it first waits.
    match request {
        CameraRequest::List { reply } => spawn_local(async move { reply.send(list().await) }),
        CameraRequest::Open { options, reply } => {
            spawn_local(async move { reply.send(open(&options).await) });
        }
    }
}

fn document() -> Result<Document, DeviceError> {
    web_sys::window()
        .and_then(|window| window.document())
        .ok_or(DeviceError::Unavailable)
}

/// Browsers hide the cameras from pages that are not served securely.
fn devices() -> Result<MediaDevices, DeviceError> {
    let window = web_sys::window().ok_or(DeviceError::Unavailable)?;
    let devices = Reflect::get(&window.navigator(), &"mediaDevices".into());
    devices
        .ok()
        .and_then(|devices| devices.dyn_into().ok())
        .ok_or(DeviceError::Unsupported)
}

fn platform_error(error: &JsValue) -> DeviceError {
    let message = match error.dyn_ref::<js_sys::Error>() {
        Some(error) => String::from(error.message()),
        None => match error.dyn_ref::<DomException>() {
            Some(error) => error.message(),
            None => format!("{error:?}"),
        },
    };
    DeviceError::Platform { code: 0, message }
}

async fn list() -> Result<Vec<CameraInfo>, DeviceError> {
    let found = devices()?.enumerate_devices();
    let found = JsFuture::from(found.map_err(|error| platform_error(&error))?).await;
    let found: Array = found
        .map_err(|error| platform_error(&error))?
        .unchecked_into();
    Ok(found
        .iter()
        .map(|device| device.unchecked_into::<MediaDeviceInfo>())
        .filter(|device| device.kind() == MediaDeviceKind::Videoinput)
        .map(|device| CameraInfo::new(device.device_id(), device.label()))
        .collect())
}

/// An object with these properties.
fn object<const N: usize>(properties: [(&str, JsValue); N]) -> JsValue {
    let object = Object::new();
    for (name, value) in properties {
        // Fails only for objects that are frozen.
        let _ = Reflect::set(&object, &name.into(), &value);
    }
    object.into()
}

fn constraints(options: &CameraOptions) -> MediaStreamConstraints {
    let ideal = |value: JsValue| object([("ideal", value)]);
    let facing = match options.facing {
        Some(Facing::Front) => "user",
        // A computer has none, and takes what it has.
        Some(Facing::Back) | None => "environment",
    };
    let which = match &options.id {
        // What `list` says before the user allowed the camera.
        Some(id) if !id.is_empty() => ("deviceId", object([("exact", JsValue::from(id.as_str()))])),
        _ => ("facingMode", ideal(facing.into())),
    };
    let video = object([
        which,
        ("width", ideal(options.size.width.into())),
        ("height", ideal(options.size.height.into())),
        ("frameRate", ideal(options.frame_rate.into())),
    ]);
    let constraints = MediaStreamConstraints::new();
    constraints.set_video(&video);
    constraints
}

async fn ask(options: &CameraOptions) -> Result<MediaStream, DeviceError> {
    let error = match devices()?.get_user_media_with_constraints(&constraints(options)) {
        Ok(stream) => match JsFuture::from(stream).await {
            Ok(stream) => return Ok(stream.unchecked_into()),
            Err(error) => error,
        },
        Err(error) => error,
    };
    let name = error.dyn_ref::<DomException>().map(DomException::name);
    Err(match name.as_deref() {
        Some("NotAllowedError") => {
            // A prompt that was only closed may open again.
            let now = permissions::status(Permission::Camera).await;
            match now.map(|status| status.require(Permission::Camera)) {
                Ok(Err(refused)) => refused,
                // The user did allow it: the system or the page does not.
                Ok(Ok(())) | Err(_) => DeviceError::PermissionDenied {
                    permission: Permission::Camera,
                    can_ask_again: false,
                },
            }
        }
        Some("NotFoundError" | "OverconstrainedError") => DeviceError::Unavailable,
        Some("NotReadableError" | "AbortError") => DeviceError::Busy,
        Some("SecurityError") => DeviceError::Unsupported,
        _ => platform_error(&error),
    })
}

/// A stream that is turned off, unless it is taken out.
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

async fn open(options: &CameraOptions) -> Result<Camera, DeviceError> {
    let stream = Stream(ask(options).await?);
    let track: MediaStreamTrack = stream
        .0
        .get_video_tracks()
        .get(0)
        .dyn_into()
        .map_err(|_| DeviceError::Unavailable)?;
    let element: HtmlVideoElement = document()?
        .create_element("video")
        .map_err(|error| platform_error(&error))?
        .unchecked_into();
    element.set_muted(true);
    // Phones would play it in full screen otherwise.
    let _ = element.set_attribute("playsinline", "");
    element.set_src_object(Some(&stream.0));
    // A camera that ends before its first frame would never play.
    let ended = Promise::new(&mut |ended, _| {
        let _ = track.add_event_listener_with_callback("ended", &ended);
    });
    let plays = element.play().map_err(|error| platform_error(&error))?;
    JsFuture::from(Promise::race(&Array::of2(&plays, &ended)))
        .await
        .map_err(|error| platform_error(&error))?;
    if track.ready_state() == MediaStreamTrackState::Ended {
        return Err(DeviceError::Unavailable);
    }

    let text = |from: &JsValue, name: &str| {
        let value = Reflect::get(from, &name.into()).ok();
        value.and_then(|value| value.as_string())
    };
    let settings: JsValue = track.get_settings().into();
    let id = text(&settings, "deviceId").unwrap_or_default();
    let info = CameraInfo::new(id, track.label());
    let info = match text(&settings, "facingMode").as_deref() {
        Some("user") => info.with_facing(Facing::Front),
        Some("environment") => info.with_facing(Facing::Back),
        _ => info,
    };
    let has_torch = has_torch(&track);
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
    OPEN.with_borrow_mut(|open| open.insert(id, playing));
    let opened = Opened {
        info,
        has_torch,
        takes_photos: true,
        zoom: None,
        control: Box::new(Close(id)),
    };
    Ok(Camera::new(opened, output))
}

/// Turns the camera off when the app drops it.
struct Close(u64);

impl Drop for Close {
    fn drop(&mut self) {
        let playing = OPEN.with_borrow_mut(|open| open.remove(&self.0));
        drop(playing);
    }
}

impl Control for Close {
    fn run(&self, command: Command) {
        // The dropped reply answers otherwise.
        let Some(playing) = OPEN.with_borrow(|open| open.get(&self.0).cloned()) else {
            return;
        };
        match command {
            Command::Photo(reply) => {
                spawn_local(async move { reply.send(playing.take_photo().await) });
            }
            Command::Torch(on, reply) => {
                spawn_local(async move { reply.send(set_torch(&playing.track, on).await) });
            }
            // Not offered.
            Command::Zoom(..) => {}
        }
    }
}

/// `web-sys` does not know this capability, nor do all browsers know any.
fn has_torch(track: &MediaStreamTrack) -> bool {
    let call = |name: &str| {
        let function = Reflect::get(track, &name.into()).ok()?;
        function.dyn_into::<Function>().ok()?.call0(track).ok()
    };
    call("getCapabilities")
        .and_then(|can| Reflect::get(&can, &"torch".into()).ok())
        .is_some_and(|torch| torch.is_truthy())
}

async fn set_torch(track: &MediaStreamTrack, on: bool) -> Result<(), DeviceError> {
    let torch = Array::of1(&object([("torch", on.into())]));
    let wanted = object([("advanced", torch.into())]);
    let set = Reflect::get(track, &"applyConstraints".into())
        .and_then(|function| function.dyn_into::<Function>())
        .and_then(|function| function.call1(track, &wanted))
        .map_err(|error| platform_error(&error))?;
    JsFuture::from(Promise::from(set))
        .await
        .map_err(|error| platform_error(&error))?;
    Ok(())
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
        let on_end: Closure<dyn FnMut()> =
            on(|playing| playing.output.fail(DeviceError::Unavailable));
        self.track
            .set_onended(Some(on_end.as_ref().unchecked_ref()));
        *self.on_end.borrow_mut() = Some(on_end);
        *self.on_frame.borrow_mut() = Some(on(|playing| {
            playing.show();
            playing.await_frame();
        }));
        self.show();
        self.await_frame();
    }

    /// `web-sys` has no name for this yet. Browsers from before 2024 may not
    /// know it either: there the frames come as often as the page is drawn.
    fn await_frame(&self) {
        let request = Reflect::get(&self.element, &"requestVideoFrameCallback".into())
            .ok()
            .and_then(|request| request.dyn_into::<Function>().ok());
        let on_frame = self.on_frame.borrow();
        let Some(on_frame) = &*on_frame else {
            return;
        };
        if let Some(request) = request {
            let _ = request.call1(&self.element, on_frame.as_ref());
        } else if let Some(window) = web_sys::window() {
            let _ = window.request_animation_frame(on_frame.as_ref().unchecked_ref());
        }
    }

    fn show(&self) {
        if let Some(frame) = VideoFrame::from_video_element(self.element.clone()) {
            self.output.show(frame);
        }
    }

    /// Lets the browser compress what the element shows now, away from the
    /// page's thread.
    async fn take_photo(&self) -> Result<Photo, DeviceError> {
        const QUALITY: f64 = 0.92;
        let size = PhysicalSize::new(self.element.video_width(), self.element.video_height());
        if size.is_zero() {
            return Err(DeviceError::Unavailable);
        }
        let (x, y, part) = self.output.zoomed(size);
        let canvas = document()?.create_element("canvas");
        let canvas: HtmlCanvasElement = canvas
            .map_err(|error| platform_error(&error))?
            .unchecked_into();
        canvas.set_width(part.width);
        canvas.set_height(part.height);
        let (width, height) = (f64::from(part.width), f64::from(part.height));
        let context = canvas
            .get_context("2d")
            .map_err(|error| platform_error(&error))?;
        let context: CanvasRenderingContext2d =
            context.ok_or(DeviceError::Unavailable)?.unchecked_into();
        context
            .draw_image_with_html_video_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                &self.element,
                x.into(),
                y.into(),
                width,
                height,
                0.,
                0.,
                width,
                height,
            )
            .map_err(|error| platform_error(&error))?;
        let blob = Promise::new(&mut |done, fail| {
            let asked =
                canvas.to_blob_with_type_and_encoder_options(&done, "image/jpeg", &QUALITY.into());
            if let Err(error) = asked {
                let _ = fail.call1(&JsValue::NULL, &error);
            }
        });
        let read = async {
            let blob: Blob = JsFuture::from(blob).await?.dyn_into()?;
            JsFuture::from(blob.array_buffer()).await
        };
        let bytes = read.await.map_err(|error| platform_error(&error))?;
        Ok(Photo::new(Uint8Array::new(&bytes).to_vec()))
    }
}
