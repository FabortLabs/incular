//! YUV frames: luma at full size and color at less, as cameras and video
//! decoders store them. The image shader reads the planes where they are and
//! converts what it samples, so showing a frame takes no pass and no RGB copy.

use incular_platform::PhysicalSize;

use super::GpuTextureError;
use ::wgpu::TextureFormat;

/// How the samples of a YUV frame lie in its planes.
///
/// Color planes round odd sizes up. Letters give the order in memory: `Y` is
/// luma, `U` blue (Cb) and `V` red (Cr).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum YuvLayout {
    /// `Y`, then `UV` pairs at half width and height: what hardware decoders
    /// and most cameras produce.
    Nv12,
    /// [`Self::Nv12`] with `VU` pairs, as older Android cameras have it.
    Nv21,
    /// [`Self::Nv12`] with 10 bits in the high end of little-endian 16-bit
    /// samples. Needs a device with 16-bit normalized textures.
    P010,
    /// `Y`, `U` and `V`, the last two at half width and height: software
    /// decoders.
    I420,
    /// `Y`, `U` and `V`, the last two at half width: many JPEG images, and so
    /// MJPEG webcams.
    I422,
    /// `Y`, `U` and `V`, all at full size.
    I444,
    /// One plane of `YUYV`, two pixels in four bytes: uncompressed webcams.
    Yuy2,
    /// One plane of `UYVY`.
    Uyvy,
}

/// A texture the shader reads a frame through.
#[derive(Clone, Copy)]
pub(super) struct Plane {
    pub(super) format: TextureFormat,
    pub(super) size: PhysicalSize,
}

impl YuvLayout {
    /// The textures for a frame of `size`. Packed layouts take two over the
    /// same bytes: one with a texel per pixel, one with a texel per pair.
    pub(super) fn textures(self, size: PhysicalSize) -> impl ExactSizeIterator<Item = Plane> {
        use TextureFormat::{R8Unorm, R16Unorm, Rg8Unorm, Rg16Unorm, Rgba8Unorm};

        let formats: &'static [TextureFormat] = match self {
            Self::Nv12 | Self::Nv21 => &[R8Unorm, Rg8Unorm],
            Self::P010 => &[R16Unorm, Rg16Unorm],
            Self::I420 | Self::I422 | Self::I444 => &[R8Unorm, R8Unorm, R8Unorm],
            Self::Yuy2 | Self::Uyvy => &[Rg8Unorm, Rgba8Unorm],
        };
        let half = |length: u32| length.div_ceil(2);
        let color = match self {
            Self::Nv12 | Self::Nv21 | Self::P010 | Self::I420 => {
                PhysicalSize::new(half(size.width), half(size.height))
            }
            Self::I422 | Self::Yuy2 | Self::Uyvy => {
                PhysicalSize::new(half(size.width), size.height)
            }
            Self::I444 => size,
        };
        formats
            .iter()
            .enumerate()
            .map(move |(index, &format)| Plane {
                format,
                size: if index == 0 { size } else { color },
            })
    }

    /// How many planes the frame has in memory.
    #[must_use]
    pub const fn plane_count(self) -> usize {
        match self {
            Self::Nv12 | Self::Nv21 | Self::P010 => 2,
            Self::I420 | Self::I422 | Self::I444 => 3,
            Self::Yuy2 | Self::Uyvy => 1,
        }
    }

    /// The memory plane that the texture `index` of [`Self::textures`] reads.
    pub(super) const fn memory_plane(self, index: usize) -> usize {
        match self {
            Self::Yuy2 | Self::Uyvy => 0,
            _ => index,
        }
    }

    /// Tells `yuv_image_shader.wgsl` where the samples are.
    const fn packing(self) -> u32 {
        match self {
            Self::Nv12 | Self::P010 => 0,
            Self::Nv21 => 1,
            Self::I420 | Self::I422 | Self::I444 => 2,
            Self::Yuy2 => 3,
            Self::Uyvy => 4,
        }
    }
}

/// Which colors the samples of a YUV frame stand for. The producer knows:
/// guessing wrong shows slightly wrong greens and skin tones for the matrix,
/// and too much or too little contrast for the range.
///
/// The default, BT.709 with limited range, is what HD video uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct YuvColor {
    pub matrix: YuvMatrix,
    pub range: YuvRange,
}

impl YuvColor {
    #[must_use]
    pub const fn new(matrix: YuvMatrix, range: YuvRange) -> Self {
        Self { matrix, range }
    }
}

/// The standard that defines how RGB became YUV.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum YuvMatrix {
    /// Standard definition video, JPEG, and most webcams.
    Bt601,
    /// HD video.
    #[default]
    Bt709,
    /// Ultra HD and HDR video. HDR brightness is not mapped to the screen's:
    /// such a frame looks pale.
    Bt2020,
}

/// Which part of the number range the samples use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum YuvRange {
    /// Black is 16 and white 235 in 8 bits: video.
    #[default]
    Limited,
    /// Black is 0 and white 255: JPEG and many cameras.
    Full,
}

/// One plane of a YUV frame in CPU memory, for
/// [`GpuTexture::write_yuv`](super::GpuTexture::write_yuv).
#[derive(Clone, Copy, Debug)]
pub struct YuvPlane<'a> {
    /// The rows, from the top. The last one may end without padding.
    pub data: &'a [u8],
    /// Bytes from one row to the next.
    pub stride: u32,
}

impl YuvPlane<'_> {
    /// Checks that the plane holds what `texture` needs of it.
    pub(super) fn holds(&self, texture: Plane) -> Result<(), GpuTextureError> {
        let texel = texture.format.block_copy_size(None).unwrap_or(1);
        let row = u64::from(texture.size.width) * u64::from(texel);
        let stride = u64::from(self.stride);
        let rows = u64::from(texture.size.height.saturating_sub(1));
        if stride < row || (self.data.len() as u64) < rows * stride + row {
            return Err(GpuTextureError::InvalidPlanes);
        }
        Ok(())
    }
}

/// Conversions the shader can pick from: every color at both sample depths.
const CONVERSIONS: usize = 12;

/// `[y, u, v, 1]` weights of red, green and blue.
type Conversion = [[f32; 4]; 3];

/// What `sampling.y` of a YUV draw tells the shader.
pub(super) fn shader_code(layout: YuvLayout, color: YuvColor) -> f32 {
    let deep = layout == YuvLayout::P010;
    let conversion = color.matrix as u32 * 4 + color.range as u32 * 2 + u32::from(deep);
    // Small enough for a float to hold exactly.
    (layout.packing() * 32 + conversion) as f32
}

/// The table [`shader_code`] indexes.
pub(super) fn conversions() -> [Conversion; CONVERSIONS] {
    std::array::from_fn(|index| {
        let matrix = [YuvMatrix::Bt601, YuvMatrix::Bt709, YuvMatrix::Bt2020][index / 4];
        let range = [YuvRange::Limited, YuvRange::Full][index / 2 % 2];
        conversion(YuvColor { matrix, range }, index % 2 == 1)
    })
}

fn conversion(YuvColor { matrix, range }: YuvColor, deep: bool) -> Conversion {
    let (red, blue) = match matrix {
        YuvMatrix::Bt601 => (0.299, 0.114),
        YuvMatrix::Bt709 => (0.2126, 0.0722),
        YuvMatrix::Bt2020 => (0.2627, 0.0593),
    };
    let green = 1. - red - blue;
    // The texture unit divides by the largest number of the format. In steps
    // of an 8-bit sample, which 10 bits split in four:
    let steps: f64 = if deep { 65535. / 256. } else { 255. };
    let (black, white, color) = match range {
        YuvRange::Limited => (16., 235., 224.),
        YuvRange::Full if deep => (0., 1023. / 4., 1023. / 4.),
        YuvRange::Full => (0., 255., 255.),
    };
    let luma = steps / (white - black);
    let chroma = steps / color;
    [
        [0., 2. * (1. - red)],
        [
            -2. * blue * (1. - blue) / green,
            -2. * red * (1. - red) / green,
        ],
        [2. * (1. - blue), 0.],
    ]
    .map(|[u, v]| {
        let offset = -black / (white - black) - (u + v) * 128. / color;
        [luma, u * chroma, v * chroma, offset].map(|weight| weight as f32)
    })
}
