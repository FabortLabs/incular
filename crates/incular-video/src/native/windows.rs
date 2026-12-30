//! Direct3D textures that another device shares through an NT handle.

mod reader;

use super::ReusedImports;
use crate::{
    VideoFrame,
    frame::{Opened, Picture, upload},
    pixels::ReadPlanes,
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_wgpu::{GpuDevice, GpuTexture, GpuTextureError, TextureAlpha};
use reader::Reading;
use std::{
    any::Any,
    fmt,
    os::windows::io::{AsHandle as _, OwnedHandle},
    sync::{Arc, Mutex},
};

/// A texture of another Direct3D device that the renderer can open. Producers
/// make a few and use them in turn: clones are the same texture, which is
/// opened once.
#[derive(Clone)]
pub struct SharedTexture {
    shared: Arc<Shared>,
    size: PhysicalSize,
}

pub(crate) struct Shared {
    handle: OwnedHandle,
    /// The texture on a device that reads it, once someone has asked for that.
    reading: Mutex<Option<Reading>>,
}

impl SharedTexture {
    /// `handle` is an NT handle of a texture of `size`; see
    /// [`GpuDevice::open_shared_texture`] for how to make one, and in which
    /// formats.
    #[must_use]
    pub fn new(handle: OwnedHandle, size: PhysicalSize) -> Self {
        Self {
            shared: Arc::new(Shared {
                handle,
                reading: Mutex::default(),
            }),
            size,
        }
    }
}

impl fmt::Debug for SharedTexture {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SharedTexture")
            .field("handle", &self.shared.handle)
            .field("size", &self.size)
            .finish()
    }
}

pub(crate) struct NativePicture {
    texture: SharedTexture,
    _keep: Box<dyn Any + Send + Sync>,
}

pub(crate) type Imports = ReusedImports<Shared>;

impl VideoFrame {
    /// A frame in a texture of another Direct3D device. A Direct3D renderer on
    /// the same GPU shows it without a copy; any other gets a copy by way of
    /// the CPU. Finish the GPU work on it first.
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
        kept: Option<GpuTexture>,
        imports: &mut Imports,
    ) -> Result<Opened, GpuTextureError> {
        let SharedTexture { shared, size } = &self.texture;
        let refused = match imports.get(gpu, shared, || {
            gpu.open_shared_texture(shared.handle.as_handle())
        }) {
            Ok(texture) => {
                return Ok(Opened {
                    texture: texture.with_alpha(TextureAlpha::Opaque),
                    kept: None,
                    reads_frame: true,
                });
            }
            Err(error) => error,
        };
        // The renderer uses another GPU, or not Direct3D.
        let Ok(read) = self.read() else {
            return Err(refused);
        };
        if read.layout.check(*size, &*read.planes).is_err() {
            return Err(GpuTextureError::InvalidPlanes);
        }
        let texture = upload(gpu, kept, read.layout, *size, &*read.planes)?;
        Ok(Opened {
            kept: Some(texture.clone()),
            texture,
            reads_frame: false,
        })
    }

    pub(crate) fn read(&self) -> Result<ReadPlanes, DeviceError> {
        reader::read(&self.texture.shared)
    }
}
