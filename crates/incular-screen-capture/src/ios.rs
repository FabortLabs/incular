//! ReplayKit, which captures the app itself. The whole screen would need an
//! app extension.

use crate::{
    CaptureOptions, ScreenCapture, ScreenCaptureCapabilities, ScreenCaptureRequest, output::Output,
    pacer::Pacer,
};
use block2::RcBlock;
use incular_platform::{
    CapabilitySupport::{Supported, Unsupported},
    device::{DeviceError, DeviceReply, post_to_ui_thread},
    is_app_hidden_from_own_capture,
    permissions::Permission,
};
use incular_video::{Rotation, VideoFrame};
use objc2_core_foundation::CFString;
use objc2_core_media::{CMGetAttachment, CMSampleBuffer};
use objc2_foundation::{NSError, NSNotification, NSNotificationCenter, NSNumber};
use objc2_replay_kit::{
    RPRecordingErrorCode, RPSampleBufferType, RPScreenRecorder, RPVideoSampleOrientationKey,
};
use objc2_ui_kit::UIApplicationDidBecomeActiveNotification;
use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
    time::Duration,
};

pub(crate) const fn capabilities() -> ScreenCaptureCapabilities {
    ScreenCaptureCapabilities {
        start: Supported,
        other_apps: Unsupported,
        system_dialog: Unsupported,
        choose_display: Unsupported,
        hide_pointer: Supported,
    }
}

pub(crate) fn answer(request: ScreenCaptureRequest) {
    match request {
        ScreenCaptureRequest::Start { options, reply } if options.display.is_none() => {
            // The recorder belongs to the main thread.
            post_to_ui_thread(move || start(options, reply));
        }
        request => request.fail(DeviceError::Unsupported),
    }
}

type Reply = DeviceReply<Option<ScreenCapture>>;

/// The capture between the app and ReplayKit, which has one at a time.
struct Current {
    id: u64,
    output: Output,
    /// It runs, and `isRecording` says so. Otherwise that tells nothing.
    is_seen: bool,
}

/// Of the main thread.
#[derive(Default)]
struct State {
    last_id: u64,
    /// From the prompt on.
    current: Option<Current>,
    /// ReplayKit has yet to finish the last one.
    is_stopping: bool,
    /// Starts after that.
    waiting: Option<(CaptureOptions, Reply)>,
    is_watched: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// `None` when the user is the reason.
fn device_error(error: &NSError) -> Option<DeviceError> {
    Some(match RPRecordingErrorCode(error.code()) {
        RPRecordingErrorCode::UserDeclined => return None,
        // Parental controls or an administrator.
        RPRecordingErrorCode::Disabled => DeviceError::PermissionDenied {
            permission: Permission::ScreenCapture,
            can_ask_again: false,
        },
        RPRecordingErrorCode::AttemptToStartInRecordingState => DeviceError::Busy,
        // A phone call, a car's screen, or a screen that is mirrored.
        RPRecordingErrorCode::ActivePhoneCall
        | RPRecordingErrorCode::CarPlay
        | RPRecordingErrorCode::Interrupted
        | RPRecordingErrorCode::ContentResize => DeviceError::Unavailable,
        code => DeviceError::Platform {
            code: code.0 as i64,
            message: error.localizedDescription().to_string(),
        },
    })
}

/// Ends the capture when it is dropped.
struct Running(u64);

impl Drop for Running {
    fn drop(&mut self) {
        let id = self.0;
        post_to_ui_thread(move || stop(id));
    }
}

/// Stops the capture, unless it is over or another one runs. Main thread.
fn stop(id: u64) {
    let is_current = STATE.with_borrow_mut(|state| {
        let ended = state.current.take_if(|current| current.id == id);
        state.is_stopping |= ended.is_some();
        ended.is_some()
    });
    if !is_current {
        return;
    }
    let stopped = RcBlock::new(|_: *mut NSError| {
        post_to_ui_thread(|| {
            let waiting = STATE.with_borrow_mut(|state| {
                state.is_stopping = false;
                state.waiting.take()
            });
            if let Some((options, reply)) = waiting {
                start(options, reply);
            }
        });
    });
    // SAFETY: called on the main thread. An error says that it had ended, and
    // the block may run on any thread.
    unsafe { RPScreenRecorder::sharedRecorder().stopCaptureWithHandler(Some(&stopped)) };
}

/// Looks after a capture that ReplayKit has ended without a word, when the user
/// comes back to the app. Main thread.
fn watch() {
    if STATE.with_borrow_mut(|state| std::mem::replace(&mut state.is_watched, true)) {
        return;
    }
    let returned = RcBlock::new(|_: NonNull<NSNotification>| {
        // SAFETY: a plain getter, on the main thread, where the application
        // posts this.
        if unsafe { RPScreenRecorder::sharedRecorder().isRecording() } {
            return;
        }
        let ended = STATE.with_borrow(|state| {
            let current = state.current.as_ref().filter(|current| current.is_seen)?;
            Some((current.id, current.output.clone()))
        });
        if let Some((id, output)) = ended {
            output.close();
            stop(id);
        }
    });
    // SAFETY: a constant of UIKit, and a block that takes what the center hands
    // it. The app listens for as long as it runs.
    unsafe {
        let _ = NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(UIApplicationDidBecomeActiveNotification),
            None,
            None,
            &returned,
        );
    }
}

fn start(options: CaptureOptions, reply: Reply) {
    let reply = STATE.with_borrow_mut(|state| {
        if !state.is_stopping {
            return Some((options, reply));
        }
        match &state.waiting {
            Some((_, earlier)) if !earlier.is_abandoned() => reply.send(Err(DeviceError::Busy)),
            _ => state.waiting = Some((options, reply)),
        }
        None
    });
    let Some((options, reply)) = reply else {
        return;
    };
    // SAFETY: plain getters, on the main thread.
    let (recorder, is_available, is_recording) = unsafe {
        let recorder = RPScreenRecorder::sharedRecorder();
        let (is_available, is_recording) = (recorder.isAvailable(), recorder.isRecording());
        (recorder, is_available, is_recording)
    };
    if is_recording || STATE.with_borrow(|state| state.current.is_some()) {
        return reply.send(Err(DeviceError::Busy));
    }
    if !is_available {
        return reply.send(Err(DeviceError::Unavailable));
    }
    watch();
    let output = Output::new();
    let id = STATE.with_borrow_mut(|state| {
        state.last_id += 1;
        state.current = Some(Current {
            id: state.last_id,
            output: output.clone(),
            is_seen: false,
        });
        state.last_id
    });
    let pacer = Pacer::new(output.clone(), options.interval());
    let ends = output.clone();
    let captured = RcBlock::new(
        move |sample: NonNull<CMSampleBuffer>, kind: RPSampleBufferType, error: *mut NSError| {
            // SAFETY: the system passes a live error or null.
            if let Some(error) = unsafe { error.as_ref() } {
                match device_error(error) {
                    Some(error) => ends.fail(error),
                    None => ends.close(),
                }
                post_to_ui_thread(move || stop(id));
            } else if kind == RPSampleBufferType::Video
                && !is_app_hidden_from_own_capture()
                // SAFETY: without an error the buffer is live through this call.
                && let Some(frame) = frame(unsafe { sample.as_ref() })
            {
                pacer.show(frame);
            }
        },
    );
    let waiting = Cell::new(Some((output, reply)));
    let started = RcBlock::new(move |error: *mut NSError| {
        let Some((output, reply)) = waiting.take() else {
            return;
        };
        // SAFETY: as above.
        reply.send(match unsafe { error.as_ref() } {
            Some(error) => {
                post_to_ui_thread(move || {
                    STATE.with_borrow_mut(|state| state.current.take_if(|known| known.id == id));
                });
                device_error(error).map_or(Ok(None), Err)
            }
            None => {
                post_to_ui_thread(move || see(id));
                Ok(Some(ScreenCapture::new(output, Running(id))))
            }
        });
    });
    // SAFETY: called on the main thread. The blocks take what the method says,
    // and may run on any thread because all they hold is `Send`.
    unsafe {
        recorder.setMicrophoneEnabled(false);
        recorder.setCameraEnabled(false);
        recorder.startCaptureWithHandler_completionHandler(Some(&captured), Some(&started));
    }
}

/// Notes whether ReplayKit tells of the capture that has just started.
fn see(id: u64) {
    // SAFETY: a plain getter, on the main thread.
    let is_seen = unsafe { RPScreenRecorder::sharedRecorder().isRecording() };
    STATE.with_borrow_mut(|state| {
        if let Some(current) = state.current.as_mut().filter(|current| current.id == id) {
            current.is_seen = is_seen;
        }
    });
}

fn frame(sample: &CMSampleBuffer) -> Option<VideoFrame> {
    // SAFETY: plain getters and a conversion.
    let (picture, seconds) = unsafe {
        (
            sample.image_buffer()?,
            sample.presentation_time_stamp().seconds(),
        )
    };
    Some(
        VideoFrame::from_pixel_buffer(picture)
            .with_rotation(rotation(sample))
            .with_timestamp(Duration::try_from_secs_f64(seconds).unwrap_or_default()),
    )
}

/// How far to turn the picture, which is stored as the phone's screen lies.
fn rotation(sample: &CMSampleBuffer) -> Rotation {
    // SAFETY: the key is a constant, a `CFString` is an `NSString`, and the
    // mode is not asked for.
    let orientation = unsafe {
        let key: &CFString = &*std::ptr::from_ref(RPVideoSampleOrientationKey).cast();
        CMGetAttachment(sample.as_ref(), key, std::ptr::null_mut())
    };
    let orientation = orientation.map_or(1, |orientation| {
        // SAFETY: ReplayKit documents a number.
        let number: &NSNumber = unsafe { &*std::ptr::from_ref(&*orientation).cast() };
        number.intValue()
    });
    // `CGImagePropertyOrientation`: down, right and left.
    match orientation {
        3 => Rotation::Half,
        6 => Rotation::Quarter,
        8 => Rotation::ThreeQuarters,
        _ => Rotation::None,
    }
}
