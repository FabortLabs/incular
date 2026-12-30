//! Systems without a store that this crate knows.

use crate::{SecretCapabilities, SecretRequest};
use incular_platform::{CapabilitySupport::Unsupported, device::DeviceError};

pub(crate) fn capabilities() -> SecretCapabilities {
    SecretCapabilities {
        store: Unsupported,
        system_store: Unsupported,
    }
}

pub(crate) fn answer(request: SecretRequest) {
    request.fail(DeviceError::Unsupported);
}
