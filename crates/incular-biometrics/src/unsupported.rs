//! Browsers offer passkeys, which prove something only to a server. A check
//! within the page would prove nothing, so there is none.

use crate::{BiometricCapabilities, BiometricRequest};
use incular_platform::{CapabilitySupport::Unsupported, device::DeviceError};

pub(crate) const CAPABILITIES: BiometricCapabilities = BiometricCapabilities {
    verify: Unsupported,
    biometrics_only: Unsupported,
    system_prompt: Unsupported,
};

pub(crate) fn answer(request: BiometricRequest) {
    request.answer(Err(DeviceError::Unsupported.into()));
}
