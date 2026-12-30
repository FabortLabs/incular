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
    permissions::Permission,
};
use incular_video::{Rotation, VideoFrame};
use objc2_core_foundation::CFString;
use objc2_core_media::{CMGetAttachment, CMSampleBuffer};
use objc2_foundation::{NSError, NSNumber};
use objc2_replay_kit::{
    RPRecordingErrorCode, RPSampleBufferType, RPScreenRecorder, RPVideoSampleOrientationKey,
};
use std::{cell::Cell, ptr::NonNull, time::Duration};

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
            post_to_ui_thread(move || start(&options, reply));
        }
        request => request.fail(DeviceError::Unsupported),
    }
}

thread_local! {
    /// The app captures, or the user is being asked. Of the main thread.
    static IS_RUNNING: Cell<bool> = const { Cell::new(false) };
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
struct Running;

impl Drop for Running {
    fn drop(&mut self) {
        post_to_ui_thread(|| {
            let stopped = RcBlock::new(|_: *mut NSError| {
                // Only now may the next one start.
                post_to_ui_thread(|| IS_RUNNING.set(false));
            });
            // SAFETY: called on the main thread. An error says that it had
            // ended, and the block may run on any thread.
            unsafe { RPScreenRecorder::sharedRecorder().stopCaptureWithHandler(Some(&stopped)) };
        });
    }
}

fn start(options: &CaptureOptions, reply: DeviceReply<Option<ScreenCapture>>) {
    // SAFETY: plain getters, on the main thread.
    let (recorder, is_available, is_recording) = unsafe {
        let recorder = RPScreenRecorder::sharedRecorder();
        let (is_available, is_recording) = (recorder.isAvailable(), recorder.isRecording());
        (recorder, is_available, is_recording)
    };
    if IS_RUNNING.get() || is_recording {
        return reply.send(Err(DeviceError::Busy));
    }
    if !is_available {
        return reply.send(Err(DeviceError::Unavailable));
    }
    IS_RUNNING.set(true);

    let output = Output::new();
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
            } else if kind == RPSampleBufferType::Video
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
                post_to_ui_thread(|| IS_RUNNING.set(false));
                device_error(error).map_or(Ok(None), Err)
            }
            None => Ok(Some(ScreenCapture::new(output, Running))),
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
