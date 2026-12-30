//! Which microphones a Mac has. It has no session to arrange.

use super::Queue;
use crate::MicrophoneInfo;
use incular_platform::device::DeviceError;
use objc2::rc::autoreleasepool;
use objc2_av_foundation::{AVCaptureDevice, AVMediaTypeAudio};
use std::sync::Arc;

/// The one that the system prefers comes first. Their ids are those of Core
/// Audio.
#[allow(clippy::unnecessary_wraps, reason = "iOS can fail")]
pub(super) fn microphones() -> Result<Vec<MicrophoneInfo>, DeviceError> {
    Ok(autoreleasepool(|_| {
        // SAFETY: plain queries with a constant of AVFoundation.
        unsafe {
            let Some(audio) = AVMediaTypeAudio else {
                return Vec::new();
            };
            #[allow(
                deprecated,
                reason = "its successor wants to know every kind of microphone by name"
            )]
            let mut devices = AVCaptureDevice::devicesWithMediaType(audio).to_vec();
            if let Some(preferred) = AVCaptureDevice::defaultDeviceWithMediaType(audio) {
                devices.sort_by_key(|device| device.uniqueID() != preferred.uniqueID());
            }
            let infos = devices.iter().map(|device| {
                MicrophoneInfo::new(
                    device.uniqueID().to_string(),
                    device.localizedName().to_string(),
                )
            });
            infos.collect()
        }
    }))
}

#[allow(clippy::unnecessary_wraps, reason = "iOS can fail")]
pub(super) fn start_recording(_microphone: Option<&str>) -> Result<(), DeviceError> {
    Ok(())
}

/// Nothing interrupts a Mac's sound.
pub(super) struct Watch;

impl Watch {
    pub(super) fn new(_queue: &Arc<Queue>) -> Self {
        Self
    }
}
