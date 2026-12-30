//! Systems without a camera that Incular knows.

use crate::{CameraCapabilities, CameraRequest};
use incular_platform::{CapabilitySupport::Unsupported, device::DeviceError};

pub(crate) const CAPABILITIES: CameraCapabilities = CameraCapabilities {
    open: Unsupported,
    torch: Unsupported,
    full_size_photos: Unsupported,
};

pub(crate) fn answer(request: CameraRequest) {
    request.fail(DeviceError::Unsupported);
}
