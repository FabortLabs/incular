//! Systems whose screen Incular cannot capture.

use crate::{ScreenCaptureCapabilities, ScreenCaptureRequest};
use incular_platform::{CapabilitySupport::Unsupported, device::DeviceError};

pub(crate) const fn capabilities() -> ScreenCaptureCapabilities {
    ScreenCaptureCapabilities {
        start: Unsupported,
        other_apps: Unsupported,
        system_dialog: Unsupported,
        choose_display: Unsupported,
        hide_pointer: Unsupported,
    }
}

pub(crate) fn answer(request: ScreenCaptureRequest) {
    request.fail(DeviceError::Unsupported);
}
