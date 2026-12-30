//! dma-bufs, in which PipeWire, V4L2, GBM and VA-API hand frames over.

use super::ReusedImports;
use crate::{
    VideoFrame,
    frame::{Opened, Picture},
    pixels::ReadPlanes,
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_wgpu::{DmaBuf, DmaBufPlane, GpuDevice, GpuTexture, GpuTextureError};
use std::{any::Any, sync::Arc};

pub(crate) struct NativePicture {
    buffer: Arc<DmaBuf>,
    _keep: Box<dyn Any + Send + Sync>,
}

pub(crate) type Imports = ReusedImports<DmaBuf>;

impl VideoFrame {
    /// A frame in a dma-buf, which the GPU shows without a copy. It needs
    /// Vulkan; see [`GpuDevice::open_dma_buf`] for the formats, and finish the
    /// GPU work on it first.
    ///
    /// Pass the same `Arc` for every frame that comes in this buffer, so it is
    /// opened once. `keep` is dropped when the frame is no longer read: put
    /// what gives the buffer back to its producer there.
    #[must_use]
    pub fn from_dma_buf(buffer: Arc<DmaBuf>, keep: impl Send + Sync + 'static) -> Self {
        let size = PhysicalSize::new(buffer.width, buffer.height);
        Self::new(
            Picture::Native(NativePicture {
                buffer,
                _keep: Box::new(keep),
            }),
            size,
        )
    }
}

impl NativePicture {
    pub(crate) fn open(
        &self,
        gpu: &GpuDevice,
        _kept: Option<GpuTexture>,
        imports: &mut Imports,
    ) -> Result<Opened, GpuTextureError> {
        let buffer = &self.buffer;
        let texture = imports.get(gpu, buffer, || {
            let planes = buffer.planes.iter().map(|plane| {
                let fd = plane.fd.try_clone();
                fd.map(|fd| DmaBufPlane { fd, ..*plane })
            });
            gpu.open_dma_buf(DmaBuf {
                planes: planes
                    .collect::<Result<_, _>>()
                    .map_err(|error| GpuTextureError::Rejected(error.to_string()))?,
                ..**buffer
            })
        })?;
        Ok(Opened {
            texture: texture.with_alpha(incular_wgpu::TextureAlpha::Opaque),
            kept: None,
            reads_frame: true,
        })
    }

    pub(crate) fn read(&self) -> Result<ReadPlanes, DeviceError> {
        // Most lie in tiles that only the driver knows.
        Err(DeviceError::Unsupported)
    }
}
