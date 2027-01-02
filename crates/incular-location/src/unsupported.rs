//! Systems whose location this crate does not know.

use crate::LocationRequest;
use incular_platform::{CapabilitySupport, device::DeviceError};

pub(crate) const fn support() -> CapabilitySupport {
    CapabilitySupport::Unsupported
}

pub(crate) fn start(request: LocationRequest, _limited: bool) {
    request.positions.fail(DeviceError::Unsupported);
}
