//! Systems without a check that this crate knows.

use crate::{BiometricCapabilities, BiometricRequest};
use incular_platform::{CapabilitySupport::Unsupported, device::DeviceError};

pub(crate) const CAPABILITIES: BiometricCapabilities = BiometricCapabilities {
    verify: Unsupported,
    biometrics_only: Unsupported,
    shows_reason: Unsupported,
};

pub(crate) fn answer(request: BiometricRequest) {
    request.answer(Err(DeviceError::Unsupported.into()));
}
