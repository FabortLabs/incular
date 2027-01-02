//! For targets without a way to their sound.

use crate::{AudioCapabilities, AudioRequest};
use incular_platform::{CapabilitySupport::Unsupported, device::DeviceError};

pub(crate) const CAPABILITIES: AudioCapabilities = AudioCapabilities {
    record: Unsupported,
    play: Unsupported,
};

pub(crate) fn answer(request: AudioRequest) {
    request.fail(DeviceError::Unsupported);
}
