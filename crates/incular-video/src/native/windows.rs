//! Direct3D textures that another device shares through an NT handle.

use super::ReusedImports;
use crate::{
    VideoFrame,
    frame::{Opened, Picture},
    pixels::ReadPlanes,
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_wgpu::{GpuDevice, GpuTexture, GpuTextureError, TextureAlpha};
use std::{
    any::Any,
    os::windows::io::{AsHandle as _, OwnedHandle},
    sync::Arc,
};

/// A texture of another Direct3D device that the renderer can open. Producers
/// make a few and use them in turn: clones are the same texture, which is
/// opened once.
#[derive(Clone, Debug)]
pub struct SharedTexture {
    handle: Arc<OwnedHandle>,
    size: PhysicalSize,
}

impl SharedTexture {
    /// `handle` is an NT handle of a texture of `size`; see
    /// [`GpuDevice::open_shared_texture`] for how to make one, and in which
    /// formats.
    #[must_use]
    pub fn new(handle: OwnedHandle, size: PhysicalSize) -> Self {
        Self {
            handle: Arc::new(handle),
            size,
        }
    }
}

pub(crate) struct NativePicture {
    texture: SharedTexture,
    _keep: Box<dyn Any + Send + Sync>,
}

pub(crate) type Imports = ReusedImports<OwnedHandle>;

impl VideoFrame {
    /// A frame in a texture of another Direct3D device on the same GPU, which
    /// shows it without a copy. Finish the GPU work on it first.
    ///
    /// `keep` is dropped when the frame is no longer read: put what lets the
    /// producer write the texture again there.
    #[must_use]
    pub fn from_shared_texture(texture: &SharedTexture, keep: impl Send + Sync + 'static) -> Self {
        Self::new(
            Picture::Native(NativePicture {
                texture: texture.clone(),
                _keep: Box::new(keep),
            }),
            texture.size,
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
        let handle = &self.texture.handle;
        let texture = imports.get(gpu, handle, || gpu.open_shared_texture(handle.as_handle()))?;
        Ok(Opened {
            texture: texture.with_alpha(TextureAlpha::Opaque),
            kept: None,
            reads_frame: true,
        })
    }

    pub(crate) fn read(&self) -> Result<ReadPlanes, DeviceError> {
        Err(DeviceError::Unsupported)
    }
}
