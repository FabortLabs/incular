//! `CVPixelBuffer`s, in which AVFoundation, ScreenCaptureKit and VideoToolbox
//! hand frames over.

use crate::{
    VideoFrame,
    frame::{Opened, Picture, upload},
    pixels::{FramePlanes, PixelLayout, PixelPlane, ReadPlanes},
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_wgpu::{
    GpuDevice, GpuTexture, GpuTextureError, RgbLayout, TextureAlpha, YuvColor, YuvLayout,
    YuvMatrix, YuvRange,
};
use objc2_core_foundation::{CFRetained, CFString, CFType};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBaseAddressOfPlane,
    CVPixelBufferGetBytesPerRow, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight,
    CVPixelBufferGetHeightOfPlane, CVPixelBufferGetIOSurface, CVPixelBufferGetPixelFormatType,
    CVPixelBufferGetPlaneCount, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVImageBufferYCbCrMatrix_ITU_R_601_4,
    kCVImageBufferYCbCrMatrix_ITU_R_2020, kCVImageBufferYCbCrMatrixKey, kCVReturnSuccess,
};
use std::ptr::null_mut;

pub(crate) struct NativePicture(Buffer);

/// A buffer that anyone may read.
#[derive(Clone)]
struct Buffer(CFRetained<CVPixelBuffer>);

// SAFETY: Core Video's buffers may be used and let go of on any thread, and
// this one is only read.
unsafe impl Send for Buffer {}
// SAFETY: as above.
unsafe impl Sync for Buffer {}

/// An `IOSurface` opens as quickly as a cache would find it.
#[derive(Default)]
pub(crate) struct Imports {}

impl VideoFrame {
    /// A frame of AVFoundation, ScreenCaptureKit or VideoToolbox, which the GPU
    /// shows without a copy. Ask those for `420v`, `420f`, `x420`, `xf20` or
    /// `BGRA`, and for buffers with an `IOSurface`.
    #[must_use]
    pub fn from_pixel_buffer(buffer: CFRetained<CVPixelBuffer>) -> Self {
        let side = |length: usize| u32::try_from(length).unwrap_or(0);
        let size = PhysicalSize::new(
            side(CVPixelBufferGetWidth(&buffer)),
            side(CVPixelBufferGetHeight(&buffer)),
        );
        Self::new(Picture::Native(NativePicture(Buffer(buffer))), size)
    }

    /// The buffer behind the frame, for AVFoundation, VideoToolbox or Vision:
    /// neither cropped nor turned. `None` if the frame is in plain memory.
    /// Others may be showing it, so only read it.
    #[must_use]
    pub fn pixel_buffer(&self) -> Option<CFRetained<CVPixelBuffer>> {
        match &*self.picture {
            Picture::Native(native) => Some(native.0.0.clone()),
            Picture::Memory { .. } => None,
        }
    }
}

impl NativePicture {
    /// The GPU of the iOS simulator cannot use the buffers, so they are copied
    /// there.
    pub(crate) fn open(
        &self,
        gpu: &GpuDevice,
        kept: Option<GpuTexture>,
        _imports: &mut Imports,
    ) -> Result<Opened, GpuTextureError> {
        let refused = match CVPixelBufferGetIOSurface(Some(&self.0.0)) {
            Some(surface) => match gpu.open_io_surface(&surface) {
                Ok(texture) => {
                    let texture = texture.with_alpha(TextureAlpha::Opaque);
                    let color = self.color();
                    return Ok(Opened {
                        texture: match color {
                            Some(color) => texture.with_yuv_color(color),
                            None => texture,
                        },
                        kept: None,
                        reads_frame: true,
                    });
                }
                Err(error) => error,
            },
            None => GpuTextureError::SharedHandlesUnsupported,
        };
        let Ok(read) = self.read() else {
            return Err(refused);
        };
        let size = PhysicalSize::new(
            CVPixelBufferGetWidth(&self.0.0) as u32,
            CVPixelBufferGetHeight(&self.0.0) as u32,
        );
        if read.layout.check(size, &*read.planes).is_err() {
            return Err(GpuTextureError::InvalidPlanes);
        }
        let texture = upload(gpu, kept, read.layout, size, &*read.planes)?;
        Ok(Opened {
            kept: Some(texture.clone()),
            texture: texture.with_yuv_color(read.color.unwrap_or_default()),
            reads_frame: false,
        })
    }

    pub(crate) fn read(&self) -> Result<ReadPlanes, DeviceError> {
        let (layout, _) = self.format().ok_or(DeviceError::Unsupported)?;
        Ok(ReadPlanes {
            layout,
            planes: Box::new(Mapped::new(self.0.clone())?),
            color: self.color(),
            size: None,
        })
    }

    fn format(&self) -> Option<(PixelLayout, YuvRange)> {
        use YuvRange::{Full, Limited};
        Some(
            match &CVPixelBufferGetPixelFormatType(&self.0.0).to_be_bytes() {
                b"420v" => (YuvLayout::Nv12.into(), Limited),
                b"420f" => (YuvLayout::Nv12.into(), Full),
                b"x420" => (YuvLayout::P010.into(), Limited),
                b"xf20" => (YuvLayout::P010.into(), Full),
                b"BGRA" => (RgbLayout::Bgra.into(), Full),
                b"RGBA" => (RgbLayout::Rgba.into(), Full),
                _ => return None,
            },
        )
    }

    /// `None` for RGB.
    fn color(&self) -> Option<YuvColor> {
        let (PixelLayout::Yuv(_), range) = self.format()? else {
            return None;
        };
        // Its successor needs macOS 12.
        #[allow(deprecated)]
        // SAFETY: the key is one of Core Video's, the mode is not asked for,
        // and the strings to compare with are constants.
        let matrix = unsafe {
            let matrix = self
                .0
                .0
                .get_attachment(kCVImageBufferYCbCrMatrixKey, null_mut());
            let is = |name: &CFString| {
                let name: &CFType = name.as_ref();
                matrix.as_deref() == Some(name)
            };
            if is(kCVImageBufferYCbCrMatrix_ITU_R_601_4) {
                YuvMatrix::Bt601
            } else if is(kCVImageBufferYCbCrMatrix_ITU_R_2020) {
                YuvMatrix::Bt2020
            } else {
                YuvMatrix::Bt709
            }
        };
        Some(YuvColor { matrix, range })
    }
}

/// A buffer locked for reading.
struct Mapped(Buffer);

impl Mapped {
    fn new(buffer: Buffer) -> Result<Self, DeviceError> {
        // SAFETY: a live buffer, which `drop` unlocks.
        let code =
            unsafe { CVPixelBufferLockBaseAddress(&buffer.0, CVPixelBufferLockFlags::ReadOnly) };
        if code == kCVReturnSuccess {
            Ok(Self(buffer))
        } else {
            Err(DeviceError::Platform {
                code: code.into(),
                message: "the frame cannot be read".into(),
            })
        }
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        // SAFETY: `new` locked it with the same flags.
        unsafe { CVPixelBufferUnlockBaseAddress(&self.0.0, CVPixelBufferLockFlags::ReadOnly) };
    }
}

impl FramePlanes for Mapped {
    fn plane(&self, index: usize) -> PixelPlane<'_> {
        let buffer = &*self.0.0;
        let (start, stride, rows) = if CVPixelBufferGetPlaneCount(buffer) == 0 {
            (
                CVPixelBufferGetBaseAddress(buffer),
                CVPixelBufferGetBytesPerRow(buffer),
                CVPixelBufferGetHeight(buffer),
            )
        } else {
            (
                CVPixelBufferGetBaseAddressOfPlane(buffer, index),
                CVPixelBufferGetBytesPerRowOfPlane(buffer, index),
                CVPixelBufferGetHeightOfPlane(buffer, index),
            )
        };
        let data = if start.is_null() {
            &[]
        } else {
            // SAFETY: the buffer stays locked as long as `self`, and a plane
            // is that many rows.
            unsafe { std::slice::from_raw_parts(start.cast::<u8>(), stride * rows) }
        };
        PixelPlane {
            data,
            stride: u32::try_from(stride).unwrap_or(0),
        }
    }
}
