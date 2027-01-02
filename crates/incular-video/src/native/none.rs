//! A system without frames of its own. All of its frames are in CPU memory.

use crate::{frame::Opened, pixels::ReadPlanes};
use incular_platform::device::DeviceError;
use incular_wgpu::{GpuDevice, GpuTexture, GpuTextureError};

pub(crate) enum NativePicture {}

#[derive(Default)]
pub(crate) struct Imports {}

impl NativePicture {
    pub(crate) fn open(
        &self,
        _gpu: &GpuDevice,
        _kept: Option<GpuTexture>,
        _imports: &mut Imports,
    ) -> Result<Opened, GpuTextureError> {
        match *self {}
    }

    pub(crate) fn read(&self) -> Result<ReadPlanes, DeviceError> {
        match *self {}
    }
}
