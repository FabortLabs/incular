//! Systems without a print window that this crate knows.

use crate::{PrintCapabilities, PrintRequest};
use incular_platform::{CapabilitySupport::Unsupported, device::DeviceError};

pub(crate) const CAPABILITIES: PrintCapabilities = PrintCapabilities {
    print: Unsupported,
    reports_outcome: Unsupported,
};

pub(crate) fn answer(request: PrintRequest) {
    request.answer(Err(DeviceError::Unsupported));
}
