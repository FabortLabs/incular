//! RGB frames that arrive in CPU memory, and when a producer may write over a
//! frame that the GPU was reading.

use incular_platform::PhysicalSize;

use super::{GpuDevice, GpuTexture, GpuTextureError, TextureAlpha, YuvPlane};
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;

/// The order of the channels of an 8-bit RGB frame in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RgbLayout {
    /// Red, green, blue, alpha.
    Rgba,
    /// Blue, green, red, alpha: what screens and windows are captured in.
    Bgra,
}

impl RgbLayout {
    const fn format(self) -> wgpu::TextureFormat {
        match self {
            Self::Rgba => wgpu::TextureFormat::Rgba8Unorm,
            Self::Bgra => wgpu::TextureFormat::Bgra8Unorm,
        }
    }
}

impl GpuDevice {
    /// Creates a texture for RGB frames that arrive in CPU memory. Fill it with
    /// [`GpuTexture::write_rgb`]. It is opaque unless [`GpuTexture::with_alpha`]
    /// says otherwise. Works with every renderer. YUV frames take less memory
    /// with [`Self::create_yuv_texture`].
    ///
    /// # Errors
    ///
    /// The size is zero or too large, or the device is lost.
    pub fn create_rgb_texture(
        &self,
        layout: RgbLayout,
        size: PhysicalSize,
    ) -> Result<GpuTexture, GpuTextureError> {
        let limit = self.0.device.limits().max_texture_dimension_2d;
        if size.is_zero() || size.width.max(size.height) > limit {
            return Err(GpuTextureError::UnsupportedShape);
        }
        self.checked(|| {
            let plane = self.memory_plane("incular RGB frame", layout.format(), size);
            Ok(self
                .wrap(vec![plane], None, size)
                .with_alpha(TextureAlpha::Opaque))
        })
    }

    pub(super) fn memory_plane(
        &self,
        label: &str,
        format: wgpu::TextureFormat,
        size: PhysicalSize,
    ) -> super::Plane {
        let texture = self.0.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size.width,
                height: size.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        super::Plane { texture, view }
    }

    /// Calls `done` from any thread once the GPU has finished what was
    /// submitted to it so far. A producer lets go of a frame's memory in it:
    /// commands that read the frame may still be waiting when the next one is
    /// asked for.
    ///
    /// The renderer notices only while it draws later frames, or a producer
    /// calls this again. If the device goes away first, `done` may be dropped
    /// without a call.
    pub fn on_submitted_work_done(&self, done: impl FnOnce() + Send + 'static) {
        #[cfg(not(incular_d3d11))]
        self.0.queue.on_submitted_work_done(done);
        #[cfg(incular_d3d11)]
        self.0.device.on_submitted_work_done(Box::new(done));
    }
}

impl GpuTexture {
    /// The order of the channels, if the texture holds a frame of 8-bit RGB.
    #[must_use]
    pub fn rgb_layout(&self) -> Option<RgbLayout> {
        let texture = &self.shared.planes[0].texture;
        #[cfg(not(incular_d3d11))]
        let format = texture.format();
        #[cfg(incular_d3d11)]
        let format = texture.format;
        [RgbLayout::Rgba, RgbLayout::Bgra]
            .into_iter()
            .find(|layout| self.shared.layout.is_none() && layout.format() == format)
    }

    /// Copies a frame from CPU memory into a texture of
    /// [`GpuDevice::create_rgb_texture`]. It is drawn once it is announced,
    /// like any other new contents.
    ///
    /// # Errors
    ///
    /// The texture was not made for this, or `pixels` is too short for it.
    /// Nothing is written then.
    pub fn write_rgb(&self, pixels: YuvPlane<'_>) -> Result<(), GpuTextureError> {
        let state = &*self.shared;
        if state.layout.is_some() {
            return Err(GpuTextureError::InvalidPlanes);
        }
        pixels.holds(super::yuv::Plane {
            format: ::wgpu::TextureFormat::Rgba8Unorm,
            size: state.size,
        })?;
        let texture = &state.planes[0].texture;
        #[cfg(not(incular_d3d11))]
        let is_writable = texture.usage().contains(wgpu::TextureUsages::COPY_DST);
        #[cfg(incular_d3d11)]
        let is_writable = texture.is_writable();
        if !is_writable {
            return Err(GpuTextureError::MissingUsage(
                ::wgpu::TextureUsages::COPY_DST,
            ));
        }
        self.write_plane(texture, pixels, state.size);
        Ok(())
    }

    pub(super) fn write_plane(
        &self,
        texture: &wgpu::Texture,
        memory: YuvPlane<'_>,
        size: PhysicalSize,
    ) {
        self.shared.gpu.0.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            memory.data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(memory.stride),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: size.width,
                height: size.height,
                depth_or_array_layers: 1,
            },
        );
    }
}
