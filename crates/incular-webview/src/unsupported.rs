use crate::{
    DeviceError,
    session::{Command, Reply, Shared},
};
use incular_widgets::Widget;
use std::sync::Arc;

pub(crate) fn widget(_: &Arc<Shared>) -> Result<Widget, DeviceError> {
    Err(DeviceError::Unsupported)
}
pub(crate) fn execute(_: &Arc<Shared>, _: Command, reply: Reply) {
    reply.failure(DeviceError::Unsupported);
}
pub(crate) fn dispose(_: u64) {}
