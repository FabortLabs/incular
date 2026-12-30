//! AVFoundation, for iPhones, iPads and Macs. A session keeps running while
//! the app is in the background: iOS pauses it and lets it go on by itself.

#[cfg(target_os = "ios")]
#[expect(deprecated, reason = "the successors need iOS 17 and 26")]
mod ios;

use crate::{
    Camera, CameraCapabilities, CameraInfo, CameraOptions, CameraRequest, Facing,
    handle::{Command, Control, Opened},
    output::Output,
};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
#[cfg(target_os = "macos")]
use incular_platform::CapabilitySupport::Unsupported;
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, spawn},
    permissions::{self, Permission},
};
use incular_video::VideoFrame;
use objc2::{
    AnyThread, DefinedClass as _, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
#[cfg(target_os = "macos")]
use objc2_av_foundation::AVMediaTypeVideo;
use objc2_av_foundation::{
    AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureDevicePosition,
    AVCaptureDeviceWasDisconnectedNotification, AVCaptureOutput, AVCaptureSession,
    AVCaptureSessionPreset, AVCaptureSessionPreset640x480, AVCaptureSessionPreset1280x720,
    AVCaptureSessionPreset1920x1080, AVCaptureSessionPreset3840x2160,
    AVCaptureSessionRuntimeErrorNotification, AVCaptureVideoDataOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate,
};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::{
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferPixelFormatTypeKey,
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
};
use objc2_foundation::{
    NSDictionary, NSError, NSNotification, NSNotificationCenter, NSNotificationName, NSNumber,
    NSString,
};
use std::{ptr::NonNull, sync::Arc, time::Duration};

pub(crate) const CAPABILITIES: CameraCapabilities = CameraCapabilities {
    open: Supported,
    #[cfg(target_os = "ios")]
    torch: Supported,
    #[cfg(target_os = "macos")]
    torch: Unsupported,
    #[cfg(target_os = "ios")]
    full_size_photos: Supported,
    #[cfg(target_os = "macos")]
    full_size_photos: Unsupported,
};

/// `AVErrorDeviceInUseByAnotherApplication`.
const DEVICE_IN_USE: isize = -11815;

pub(crate) fn answer(request: CameraRequest) {
    match request {
        CameraRequest::List { reply } => {
            reply.send(Ok(autoreleasepool(|_| {
                devices().iter().map(|device| info(device)).collect()
            })));
        }
        // The future of `spawn` only says when the work ended.
        CameraRequest::Open { options, reply } => drop(spawn(async move {
            let allowed = async {
                permissions::request(Permission::Camera)
                    .await?
                    .require(Permission::Camera)
            };
            match allowed.await {
                // Starting takes a while, and all that touches the session
                // has to take turns.
                Ok(()) => {
                    let queue = DispatchQueue::new("dev.incular.camera", None);
                    let camera = queue.clone();
                    queue.exec_async(move || {
                        reply.send(autoreleasepool(|_| open(&options, camera)));
                    });
                }
                Err(error) => reply.send(Err(error)),
            }
            Ok(())
        })),
    }
}

fn platform_error(error: &NSError) -> DeviceError {
    if error.code() == DEVICE_IN_USE {
        return DeviceError::Busy;
    }
    DeviceError::Platform {
        code: error.code() as i64,
        message: error.localizedDescription().to_string(),
    }
}

/// The one that the system prefers comes first.
#[cfg(target_os = "macos")]
fn devices() -> Vec<Retained<AVCaptureDevice>> {
    // SAFETY: plain queries with a constant of AVFoundation.
    unsafe {
        let Some(video) = AVMediaTypeVideo else {
            return Vec::new();
        };
        #[allow(
            deprecated,
            reason = "its successor wants to know every kind of camera by name"
        )]
        let mut devices = AVCaptureDevice::devicesWithMediaType(video).to_vec();
        if let Some(preferred) = AVCaptureDevice::defaultDeviceWithMediaType(video) {
            devices.sort_by_key(|device| device.uniqueID() != preferred.uniqueID());
        }
        devices
    }
}

#[cfg(target_os = "ios")]
use ios::devices;

fn info(device: &AVCaptureDevice) -> CameraInfo {
    // SAFETY: plain getters.
    let (id, name, position) =
        unsafe { (device.uniqueID(), device.localizedName(), device.position()) };
    let info = CameraInfo::new(id.to_string(), name.to_string());
    match position {
        AVCaptureDevicePosition::Front => info.with_facing(Facing::Front),
        AVCaptureDevicePosition::Back => info.with_facing(Facing::Back),
        _ => info,
    }
}

/// The objects of one open camera. Only its queue touches them.
struct Session {
    session: Retained<AVCaptureSession>,
    #[cfg(target_os = "ios")]
    device: Retained<AVCaptureDevice>,
    /// The output holds it weakly.
    _delegate: Retained<Delegate>,
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    #[cfg(target_os = "ios")]
    output: Output,
    #[cfg(target_os = "ios")]
    phone: ios::Phone,
}

// SAFETY: AVFoundation's session and devices may be used from any thread, one
// at a time, and the queue takes care of that.
unsafe impl Send for Session {}
// SAFETY: as above.
unsafe impl Sync for Session {}

impl Drop for Session {
    fn drop(&mut self) {
        let center = NSNotificationCenter::defaultCenter();
        for observer in &self.observers {
            let observer: &AnyObject = observer.as_ref();
            // SAFETY: what the center returned.
            unsafe { center.removeObserver(observer) };
        }
        // SAFETY: a session that was started and is not being configured.
        unsafe { self.session.stopRunning() };
    }
}

/// Turns the camera off, on its queue, because that takes a while.
struct Open {
    session: Option<Arc<Session>>,
    queue: DispatchRetained<DispatchQueue>,
}

impl Drop for Open {
    fn drop(&mut self) {
        let session = self.session.take();
        self.queue
            .exec_async(move || autoreleasepool(|_| drop(session)));
    }
}

fn open(
    options: &CameraOptions,
    queue: DispatchRetained<DispatchQueue>,
) -> Result<Camera, DeviceError> {
    let devices = devices();
    let infos = devices.iter().map(|device| info(device)).collect();
    let info = options.choose(infos).ok_or(DeviceError::Unavailable)?;
    // SAFETY: a plain getter.
    let is_it =
        |device: &Retained<AVCaptureDevice>| unsafe { device.uniqueID().to_string() == info.id() };
    let device = devices
        .into_iter()
        .find(is_it)
        .expect("it was chosen from these");

    let output = Output::new();
    let delegate = Delegate::new(output.clone(), info.facing());
    // SAFETY: the calls are made in the order that AVFoundation wants, with
    // what `can..` allowed, and the delegate gets its frames on a queue of
    // their own.
    let (session, frames) = unsafe {
        let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device)
            .map_err(|error| platform_error(&error))?;
        let session = AVCaptureSession::new();
        session.beginConfiguration();
        if !session.canAddInput(&input) {
            session.commitConfiguration();
            return Err(DeviceError::Unavailable);
        }
        session.addInput(&input);
        if let Some(preset) = preset(&session, options) {
            session.setSessionPreset(preset);
        }
        let frames = AVCaptureVideoDataOutput::new();
        frames.setVideoSettings(Some(&pixel_format()));
        frames.setAlwaysDiscardsLateVideoFrames(true);
        let frame_queue = DispatchQueue::new("dev.incular.camera.frames", None);
        frames.setSampleBufferDelegate_queue(
            Some(ProtocolObject::from_ref(&*delegate)),
            Some(&frame_queue),
        );
        if session.canAddOutput(&frames) {
            session.addOutput(&frames);
        }
        (session, frames)
    };
    #[cfg(target_os = "ios")]
    let phone = ios::Phone::new(&session, &device, &frames, info.facing());
    #[cfg(target_os = "macos")]
    drop(frames);
    // SAFETY: ends what was begun above. The device is used only here.
    #[cfg(target_os = "ios")]
    unsafe {
        session.commitConfiguration();
        set_frame_rate(&device, options.frame_rate);
        // Otherwise iPads take the camera away while the user sees another
        // app beside this one. Not all of them allow it.
        if session.isMultitaskingCameraAccessSupported() {
            session.setMultitaskingCameraAccessEnabled(true);
        }
    }
    #[cfg(target_os = "ios")]
    phone.prepare(&device);
    // SAFETY: as above.
    #[cfg(target_os = "macos")]
    unsafe {
        session.commitConfiguration();
    }

    let observers = observe(&session, &device, &output);
    // SAFETY: nothing is being configured any more.
    unsafe { session.startRunning() };
    // A Mac chooses a rate of its own as it starts.
    #[cfg(target_os = "macos")]
    // SAFETY: the device is used only here.
    unsafe {
        set_frame_rate(&device, options.frame_rate);
    }
    let session = Arc::new(Session {
        session,
        #[cfg(target_os = "ios")]
        device,
        _delegate: delegate,
        observers,
        #[cfg(target_os = "ios")]
        output: output.clone(),
        #[cfg(target_os = "ios")]
        phone,
    });
    // SAFETY: a plain getter.
    if !unsafe { session.session.isRunning() } {
        // Another app has it, or a phone call.
        return Err(DeviceError::Busy);
    }
    let opened = Opened {
        info,
        #[cfg(target_os = "ios")]
        has_torch: session.phone.has_torch,
        #[cfg(target_os = "macos")]
        has_torch: false,
        takes_photos: cfg!(target_os = "ios"),
        #[cfg(target_os = "ios")]
        zoom: Some(session.phone.zoom.clone()),
        #[cfg(target_os = "macos")]
        zoom: None,
        control: Box::new(Open {
            session: Some(session),
            queue,
        }),
    };
    Ok(Camera::new(opened, output))
}

#[cfg(target_os = "ios")]
impl Control for Open {
    fn run(&self, command: Command) {
        let Some(session) = self.session.clone() else {
            return;
        };
        let device = |change: Box<dyn FnOnce(&Session) + Send>| {
            let session = session.clone();
            self.queue
                .exec_async(move || autoreleasepool(|_| change(&session)));
        };
        match command {
            Command::Photo(reply) => ios::take_photo(session, self.queue.clone(), reply),
            Command::Torch(on, reply) => device(Box::new(move |session| {
                reply.send(ios::set_torch(&session.device, on));
            })),
            Command::Zoom(factor, reply) => device(Box::new(move |session| {
                reply.send(session.phone.set_zoom(&session.device, factor));
            })),
        }
    }
}

#[cfg(target_os = "macos")]
impl Control for Open {
    /// Nothing was offered.
    fn run(&self, _command: Command) {}
}

/// The preset whose size is closest to what the app wants. `None` leaves the
/// camera at its best.
fn preset(
    session: &AVCaptureSession,
    options: &CameraOptions,
) -> Option<&'static AVCaptureSessionPreset> {
    // SAFETY: constants of AVFoundation.
    let presets: [(u32, _); 4] = unsafe {
        [
            (640 * 480, AVCaptureSessionPreset640x480),
            (1280 * 720, AVCaptureSessionPreset1280x720),
            (1920 * 1080, AVCaptureSessionPreset1920x1080),
            (3840 * 2160, AVCaptureSessionPreset3840x2160),
        ]
    };
    let wanted = options.size.width.saturating_mul(options.size.height);
    presets
        .into_iter()
        // SAFETY: a plain query.
        .filter(|(_, preset)| unsafe { session.canSetSessionPreset(preset) })
        .min_by_key(|(area, _)| area.abs_diff(wanted))
        .map(|(_, preset)| preset)
}

/// Two planes of 8 bits with the full range, in memory that the GPU can read.
fn pixel_format() -> Retained<NSDictionary<NSString, AnyObject>> {
    let format: Retained<AnyObject> =
        NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange)
            .into_super()
            .into_super()
            .into_super();
    let surface: Retained<AnyObject> = NSDictionary::<NSString, AnyObject>::new()
        .into_super()
        .into_super();
    // SAFETY: constants of Core Video. A `CFString` is an `NSString`.
    let keys: [&NSString; 2] = unsafe {
        [
            &*std::ptr::from_ref(kCVPixelBufferPixelFormatTypeKey).cast(),
            &*std::ptr::from_ref(kCVPixelBufferIOSurfacePropertiesKey).cast(),
        ]
    };
    // iOS takes no other key than the first.
    let count = if cfg!(target_os = "ios") { 1 } else { 2 };
    NSDictionary::from_retained_objects(&keys[..count], &[format, surface][..count])
}

/// Only an upper limit: in the dark the camera may take its time. One that is
/// slower than `frames` goes as fast as it can.
///
/// # Safety
///
/// The device must not be configured from another thread.
unsafe fn set_frame_rate(device: &AVCaptureDevice, frames: u32) {
    // SAFETY: AVFoundation raises an exception for a rate outside of the
    // format's ranges, which is checked, and for a device that is not locked.
    unsafe {
        let wanted = f64::from(frames);
        let ranges = device.activeFormat().videoSupportedFrameRateRanges();
        let fits = ranges
            .iter()
            .any(|range| range.minFrameRate() <= wanted && wanted <= range.maxFrameRate());
        let duration = if fits {
            CMTime::new(1, i32::try_from(frames).unwrap_or(1))
        } else {
            let fastest = ranges
                .iter()
                .max_by(|one, other| one.maxFrameRate().total_cmp(&other.maxFrameRate()));
            match fastest {
                Some(range) if range.maxFrameRate() < wanted => range.minFrameDuration(),
                _ => return,
            }
        };
        if device.lockForConfiguration().is_ok() {
            device.setActiveVideoMinFrameDuration(duration);
            device.unlockForConfiguration();
        }
    }
}

/// Listens for the end of the camera.
fn observe(
    session: &Retained<AVCaptureSession>,
    device: &Retained<AVCaptureDevice>,
    output: &Output,
) -> Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>> {
    let center = NSNotificationCenter::defaultCenter();
    let listen = |name: &NSNotificationName, object: &AnyObject, error: DeviceError| {
        let output = output.clone();
        let ended = RcBlock::new(move |_: NonNull<NSNotification>| output.fail(error.clone()));
        // SAFETY: the block may run on any thread, and takes what the center
        // hands it.
        unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(name),
                Some(object),
                None,
                &ended,
            )
        }
    };
    let failed = DeviceError::Platform {
        code: 0,
        message: "the capture session failed".into(),
    };
    // SAFETY: constants of AVFoundation.
    let (runtime_error, disconnected) = unsafe {
        (
            AVCaptureSessionRuntimeErrorNotification,
            AVCaptureDeviceWasDisconnectedNotification,
        )
    };
    vec![
        listen(runtime_error, session, failed),
        listen(disconnected, device, DeviceError::Unavailable),
    ]
}

struct Ivars {
    output: Output,
    #[cfg(target_os = "ios")]
    turn: ios::Turn,
}

define_class!(
    // SAFETY: `NSObject` has no rules for its subclasses, and this has no
    // `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "IncularCameraFrames"]
    #[ivars = Ivars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Delegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn captured(
            &self,
            _output: &AVCaptureOutput,
            sample: &CMSampleBuffer,
            _connection: &AVCaptureConnection,
        ) {
            self.show(sample);
        }
    }
);

impl Delegate {
    #[cfg_attr(target_os = "macos", expect(unused_variables))]
    fn new(output: Output, facing: Option<Facing>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars {
            output,
            #[cfg(target_os = "ios")]
            turn: ios::Turn::new(facing),
        });
        // SAFETY: `NSObject`'s initializer.
        unsafe { msg_send![super(this), init] }
    }

    fn show(&self, sample: &CMSampleBuffer) {
        // SAFETY: plain getters of a buffer that lives through this call.
        let (picture, time) = unsafe { (sample.image_buffer(), sample.presentation_time_stamp()) };
        let Some(picture) = picture else {
            return;
        };
        // SAFETY: a plain conversion.
        let seconds = unsafe { time.seconds() };
        let frame = VideoFrame::from_pixel_buffer(picture)
            .with_timestamp(Duration::try_from_secs_f64(seconds).unwrap_or_default());
        #[cfg(target_os = "ios")]
        let frame = frame.with_rotation(self.ivars().turn.rotation());
        self.ivars().output.show(frame);
    }
}
