//! What only the cameras of phones have: several lenses, a light, photos of
//! the whole sensor, and a user who turns the device.

use super::Session;
use crate::{Facing, Photo};
use dispatch2::{DispatchQueue, DispatchRetained};
use incular_platform::device::{DeviceError, DeviceReply, post_to_ui_thread};
use incular_video::Rotation;
use objc2::{
    AnyThread, DefinedClass as _, MainThreadMarker, Message as _, define_class, exception,
    msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_av_foundation::{
    AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceDiscoverySession, AVCaptureDevicePosition,
    AVCapturePhoto, AVCapturePhotoCaptureDelegate, AVCapturePhotoOutput, AVCapturePhotoSettings,
    AVCaptureResolvedPhotoSettings, AVCaptureSession, AVCaptureTorchMode, AVCaptureVideoDataOutput,
    AVCaptureVideoOrientation, AVMediaTypeVideo, AVVideoCodecKey, AVVideoCodecTypeJPEG,
    NSValueCMVideoDimensionsExtensions as _,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSString};
use objc2_ui_kit::UIInterfaceOrientation;
use std::{
    cell::Cell,
    ops::RangeInclusive,
    panic::AssertUnwindSafe,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};

/// The kinds of cameras, the most able first. They are named, not taken from
/// AVFoundation's constants, because an older iOS lacks the last one.
const KINDS: [&str; 6] = [
    "AVCaptureDeviceTypeBuiltInTripleCamera",
    "AVCaptureDeviceTypeBuiltInDualWideCamera",
    "AVCaptureDeviceTypeBuiltInDualCamera",
    "AVCaptureDeviceTypeBuiltInWideAngleCamera",
    "AVCaptureDeviceTypeBuiltInTrueDepthCamera",
    "AVCaptureDeviceTypeExternal",
];

/// More than this is only blur.
const MOST_ZOOM: f64 = 10.;

/// One on each side of the phone, which changes lenses by itself as the user
/// zooms, and those that are plugged in.
pub(super) fn devices() -> Vec<Retained<AVCaptureDevice>> {
    let kinds: Vec<_> = KINDS.map(NSString::from_str).into_iter().collect();
    // SAFETY: plain queries. Kinds that this iOS does not know find nothing.
    unsafe {
        let found =
            AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
                &NSArray::from_retained_slice(&kinds),
                AVMediaTypeVideo,
                AVCaptureDevicePosition::Unspecified,
            )
            .devices();
        // They come in the order of `KINDS`.
        let first = |position| found.iter().find(|device| device.position() == position);
        let others = found
            .iter()
            .filter(|device| device.position() == AVCaptureDevicePosition::Unspecified);
        first(AVCaptureDevicePosition::Back)
            .into_iter()
            .chain(first(AVCaptureDevicePosition::Front))
            .chain(others)
            .collect()
    }
}

pub(super) struct Phone {
    photos: Retained<AVCapturePhotoOutput>,
    facing: Option<Facing>,
    pub(super) has_torch: bool,
    /// As the user sees it: 1 is the main lens.
    pub(super) zoom: RangeInclusive<f32>,
    /// What AVFoundation calls the zoom of the main lens. It counts from the
    /// widest one.
    main_lens: f64,
}

impl Phone {
    /// Adds what the phone has to a session that is being configured.
    pub(super) fn new(
        session: &AVCaptureSession,
        device: &AVCaptureDevice,
        frames: &AVCaptureVideoDataOutput,
        facing: Option<Facing>,
    ) -> Self {
        // SAFETY: plain getters, and an output that `canAddOutput` allowed.
        unsafe {
            let photos = AVCapturePhotoOutput::new();
            if session.canAddOutput(&photos) {
                session.addOutput(&photos);
            }
            if let Some(connection) =
                AVMediaTypeVideo.and_then(|video| frames.connectionWithMediaType(video))
            {
                // The way most sensors lie, so that it costs nothing.
                set_orientation(
                    &connection,
                    match facing {
                        Some(Facing::Front) => UIInterfaceOrientation::LandscapeLeft,
                        _ => UIInterfaceOrientation::LandscapeRight,
                    },
                );
            }
            Self {
                photos,
                facing,
                has_torch: device.hasTorch(),
                zoom: 1.0..=1.0,
                main_lens: 1.,
            }
            .with_zoom(device)
        }
    }

    fn with_zoom(mut self, device: &AVCaptureDevice) -> Self {
        // SAFETY: plain getters.
        unsafe {
            let kind = device.deviceType().to_string();
            // Only these two start with a lens wider than the main one.
            if kind == KINDS[0] || kind == KINDS[1] {
                let switches = device.virtualDeviceSwitchOverVideoZoomFactors();
                self.main_lens = switches.firstObject().map_or(1., |first| first.as_f64());
            }
            let least = device.minAvailableVideoZoomFactor() / self.main_lens;
            let most = device.maxAvailableVideoZoomFactor() / self.main_lens;
            self.zoom = least as f32..=most.min(MOST_ZOOM).max(least) as f32;
        }
        self
    }

    /// The rest, once the session has its format.
    pub(super) fn prepare(&self, device: &AVCaptureDevice) {
        // A camera opens as the user knows it.
        let _ = self.set_zoom(device, 1.);
        // SAFETY: the last of the sizes that this format allows.
        unsafe {
            let sizes = device.activeFormat().supportedMaxPhotoDimensions();
            if let Some(largest) = sizes.lastObject() {
                self.photos
                    .setMaxPhotoDimensions(largest.CMVideoDimensionsValue());
            }
        }
    }

    pub(super) fn set_zoom(
        &self,
        device: &AVCaptureDevice,
        factor: f32,
    ) -> Result<(), DeviceError> {
        configure(device, || {
            // SAFETY: AVFoundation raises an exception outside of this range.
            unsafe {
                device.setVideoZoomFactor((f64::from(factor) * self.main_lens).clamp(
                    device.minAvailableVideoZoomFactor(),
                    device.maxAvailableVideoZoomFactor(),
                ));
            }
        })
    }
}

/// Takes a photo on the session's queue, which `session` outlives until the
/// photo is there.
pub(super) fn take_photo(
    session: Arc<Session>,
    queue: DispatchRetained<DispatchQueue>,
    reply: DeviceReply<Photo>,
) {
    // Only the main thread knows how the user holds the phone.
    post_to_ui_thread(move || {
        let orientation = match session.phone.facing {
            Some(_) => interface_orientation(),
            // A camera on a cable does not turn with the phone.
            None => UIInterfaceOrientation::LandscapeRight,
        };
        let work = queue.clone();
        work.exec_async(move || autoreleasepool(|_| capture(session, queue, orientation, reply)));
    });
}

fn capture(
    session: Arc<Session>,
    queue: DispatchRetained<DispatchQueue>,
    orientation: UIInterfaceOrientation,
    reply: DeviceReply<Photo>,
) {
    if session.output.is_closed() {
        // The dropped reply answers that the camera has stopped.
        return;
    }
    let photos = session.phone.photos.clone();
    // SAFETY: a session's output with a connection, and settings that it
    // allows and that are used once.
    unsafe {
        let connection = AVMediaTypeVideo.and_then(|video| photos.connectionWithMediaType(video));
        let Some(connection) = connection.filter(|connection| connection.isActive()) else {
            // The app is in the background.
            return reply.send(Err(DeviceError::Unavailable));
        };
        set_orientation(&connection, orientation);
        let settings = match (AVVideoCodecKey, AVVideoCodecTypeJPEG) {
            (Some(key), Some(jpeg)) => {
                let jpeg: Retained<AnyObject> = jpeg.retain().into_super().into_super();
                AVCapturePhotoSettings::photoSettingsWithFormat(Some(
                    &NSDictionary::from_retained_objects(&[key], &[jpeg]),
                ))
            }
            _ => AVCapturePhotoSettings::photoSettings(),
        };
        settings.setMaxPhotoDimensions(photos.maxPhotoDimensions());
        let taker = PhotoTaker::new(reply, session, queue);
        // The system may have paused the camera since the question above, and
        // AVFoundation answers that with an exception.
        let asked = exception::catch(AssertUnwindSafe(|| {
            photos.capturePhotoWithSettings_delegate(&settings, ProtocolObject::from_ref(&*taker));
        }));
        if asked.is_err() {
            taker.end(Err(DeviceError::Unavailable));
        }
    }
}

pub(super) fn set_torch(device: &AVCaptureDevice, on: bool) -> Result<(), DeviceError> {
    let mode = if on {
        AVCaptureTorchMode::On
    } else {
        AVCaptureTorchMode::Off
    };
    // SAFETY: plain getters.
    if !unsafe { device.isTorchAvailable() && device.isTorchModeSupported(mode) } {
        // It is too hot.
        return Err(DeviceError::Unavailable);
    }
    // SAFETY: a mode that the device supports.
    configure(device, || unsafe { device.setTorchMode(mode) })
}

fn configure(device: &AVCaptureDevice, change: impl FnOnce()) -> Result<(), DeviceError> {
    // SAFETY: unlocked again below.
    unsafe { device.lockForConfiguration() }.map_err(|error| super::platform_error(&error))?;
    change();
    // SAFETY: locked above.
    unsafe { device.unlockForConfiguration() };
    Ok(())
}

fn set_orientation(connection: &AVCaptureConnection, orientation: UIInterfaceOrientation) {
    let orientation = match orientation {
        UIInterfaceOrientation::PortraitUpsideDown => AVCaptureVideoOrientation::PortraitUpsideDown,
        UIInterfaceOrientation::LandscapeLeft => AVCaptureVideoOrientation::LandscapeLeft,
        UIInterfaceOrientation::LandscapeRight => AVCaptureVideoOrientation::LandscapeRight,
        _ => AVCaptureVideoOrientation::Portrait,
    };
    // SAFETY: what the connection says it supports.
    unsafe {
        if connection.isVideoOrientationSupported() {
            connection.setVideoOrientation(orientation);
        }
        if connection.isVideoMirroringSupported() {
            connection.setAutomaticallyAdjustsVideoMirroring(false);
            connection.setVideoMirrored(false);
        }
    }
}

/// How the app stands on the screen. Main thread.
fn interface_orientation() -> UIInterfaceOrientation {
    MainThreadMarker::new()
        .and_then(incular_ios::native::view_controller)
        .and_then(|controller| controller.view()?.window()?.windowScene())
        .map_or(UIInterfaceOrientation::Portrait, |scene| {
            scene.interfaceOrientation()
        })
}

/// How far to turn the frames, which come as [`Phone::new`] ordered them.
pub(super) struct Turn {
    facing: Option<Facing>,
    /// Quarter turns, as the main thread last saw it.
    quarters: Arc<AtomicU8>,
    asked: Mutex<Option<Instant>>,
}

impl Turn {
    pub(super) fn new(facing: Option<Facing>) -> Self {
        Self {
            facing,
            quarters: Arc::new(AtomicU8::new(1)),
            asked: Mutex::new(None),
        }
    }

    /// iOS tells of a turned app only on the main thread, and not everyone, so
    /// the frames ask now and then.
    pub(super) fn rotation(&self) -> Rotation {
        const OFTEN: Duration = Duration::from_millis(100);
        // A camera on a cable does not turn with the phone.
        let Some(facing) = self.facing else {
            return Rotation::None;
        };
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if asked.is_none_or(|asked| asked.elapsed() > OFTEN) {
            *asked = Some(Instant::now());
            let quarters = self.quarters.clone();
            post_to_ui_thread(move || {
                quarters.store(turns(interface_orientation(), facing), Ordering::Relaxed);
            });
        }
        Rotation::from_degrees(i32::from(self.quarters.load(Ordering::Relaxed)) * 90)
    }
}

/// The sensor behind the screen lies the other way round than the one on the
/// back.
fn turns(orientation: UIInterfaceOrientation, facing: Facing) -> u8 {
    match (orientation, facing) {
        (UIInterfaceOrientation::LandscapeRight, Facing::Back)
        | (UIInterfaceOrientation::LandscapeLeft, Facing::Front) => 0,
        (UIInterfaceOrientation::LandscapeLeft, Facing::Back)
        | (UIInterfaceOrientation::LandscapeRight, Facing::Front) => 2,
        (UIInterfaceOrientation::PortraitUpsideDown, _) => 3,
        _ => 1,
    }
}

struct PhotoIvars {
    reply: Cell<Option<DeviceReply<Photo>>>,
    /// The output holds it weakly, so it holds itself until the last call.
    this: Cell<Option<Retained<PhotoTaker>>>,
    /// Without its session there would be no photo.
    session: Cell<Option<(Arc<Session>, DispatchRetained<DispatchQueue>)>>,
}

define_class!(
    // SAFETY: `NSObject` has no rules for its subclasses, and this has no
    // `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "IncularPhotoTaker"]
    #[ivars = PhotoIvars]
    struct PhotoTaker;

    unsafe impl NSObjectProtocol for PhotoTaker {}

    unsafe impl AVCapturePhotoCaptureDelegate for PhotoTaker {
        #[unsafe(method(captureOutput:didFinishProcessingPhoto:error:))]
        fn processed(
            &self,
            _output: &AVCapturePhotoOutput,
            photo: &AVCapturePhoto,
            error: Option<&NSError>,
        ) {
            // SAFETY: a plain getter.
            let file = unsafe { photo.fileDataRepresentation() };
            self.finish(match (error, file) {
                (Some(error), _) => Err(super::platform_error(error)),
                (None, Some(file)) => Ok(Photo::new(file.to_vec())),
                (None, None) => Err(DeviceError::Unavailable),
            });
        }

        /// The last call, whatever happened.
        #[unsafe(method(captureOutput:didFinishCaptureForResolvedSettings:error:))]
        fn finished(
            &self,
            _output: &AVCapturePhotoOutput,
            _settings: &AVCaptureResolvedPhotoSettings,
            error: Option<&NSError>,
        ) {
            self.end(Err(
                error.map_or(DeviceError::Unavailable, super::platform_error)
            ));
        }
    }
);

impl PhotoTaker {
    fn new(
        reply: DeviceReply<Photo>,
        session: Arc<Session>,
        queue: DispatchRetained<DispatchQueue>,
    ) -> Retained<Self> {
        let this = Self::alloc().set_ivars(PhotoIvars {
            reply: Cell::new(Some(reply)),
            this: Cell::new(None),
            session: Cell::new(Some((session, queue))),
        });
        // SAFETY: `NSObject`'s initializer.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.ivars().this.set(Some(this.clone()));
        this
    }

    /// No more calls come.
    fn end(&self, result: Result<Photo, DeviceError>) {
        self.finish(result);
        if let Some((session, queue)) = self.ivars().session.take() {
            // The last to have it turns the camera off, on its queue.
            queue.exec_async(move || autoreleasepool(|_| drop(session)));
        }
        drop(self.ivars().this.take());
    }

    /// Only the first answer counts.
    fn finish(&self, result: Result<Photo, DeviceError>) {
        if let Some(reply) = self.ivars().reply.take() {
            reply.send(result);
        }
    }
}
