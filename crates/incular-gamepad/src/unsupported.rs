use crate::{Backend, DeviceError};
pub(crate) fn open() -> Result<Box<dyn Backend>, DeviceError> {
    Err(DeviceError::Unsupported)
}
