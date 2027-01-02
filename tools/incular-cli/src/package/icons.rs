//! The app's icon in the sizes and files each system wants.

use crate::config::{AppConfig, FILE_NAME};
use anyhow::{Context, Result, bail};
use image::{ExtendedColorType, ImageEncoder as _, Rgba, RgbaImage, imageops};
use std::{
    io::{Cursor, Read as _},
    path::Path,
};

/// The smallest picture that is sharp everywhere: Finder and app stores show
/// icons this large.
const MIN_SIZE: u32 = 512;
const MAX_SIZE: u32 = 8192;
const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// A square picture, with its colors multiplied by their opacity so that
/// resizing doesn't bleed the color of transparent pixels into the edges.
#[derive(Clone, Debug)]
pub struct Icon(RgbaImage);

impl Icon {
    /// `[package] icon` from beside `Incular.toml` in `dir`, or a plain tile.
    pub fn load(config: &AppConfig, dir: &Path) -> Result<Self> {
        if let Some(icon) = Self::configured(config, dir)? {
            return Ok(icon);
        }
        eprintln!(
            "note: the app gets a plain icon; name a square PNG of {MIN_SIZE} pixels or more \
             as `icon` under [package] in {FILE_NAME}"
        );
        Ok(Self::plain(&config.id))
    }

    /// Reads only explicitly configured branding. Normal builds without one
    /// preserve their existing resources instead of generating a default tile.
    pub fn configured(config: &AppConfig, dir: &Path) -> Result<Option<Self>> {
        let Some(path) = &config.package.icon else {
            return Ok(None);
        };
        let path = dir.join(path);
        let mut bytes = Vec::new();
        let metadata = std::fs::metadata(&path)
            .with_context(|| format!("package.icon: cannot read {}", path.display()))?;
        if !metadata.is_file() || metadata.len() > MAX_BYTES {
            bail!(
                "package.icon: {} must be a regular PNG file of at most 64 MiB",
                path.display()
            );
        }
        let file = std::fs::File::open(&path)
            .with_context(|| format!("package.icon: cannot read {}", path.display()))?;
        if !file.metadata()?.is_file() {
            bail!("package.icon: {} is not a file", path.display());
        }
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        Self::from_png(&bytes)
            .with_context(|| format!("package.icon: {}", path.display()))
            .map(Some)
    }

    /// Reads a PNG file's contents.
    pub fn from_png(bytes: &[u8]) -> Result<Self> {
        if bytes.len() as u64 > MAX_BYTES {
            bail!("PNG exceeds the 64 MiB icon file limit");
        }
        let mut reader =
            image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_SIZE);
        limits.max_image_height = Some(MAX_SIZE);
        reader.limits(limits);
        let mut image = reader
            .decode()
            .context("is not a supported PNG picture (maximum 8192×8192)")?
            .into_rgba8();
        let (width, height) = image.dimensions();
        if width != height || width < MIN_SIZE {
            bail!("is {width} by {height} pixels; use a square of {MIN_SIZE} or more");
        }
        for pixel in image.pixels_mut() {
            let alpha = u16::from(pixel[3]);
            for channel in &mut pixel.0[..3] {
                // At most 255, since both factors are.
                *channel = (u16::from(*channel) * alpha / 255) as u8;
            }
        }
        Ok(Self(image))
    }

    /// A rounded tile with a ring, in a color of the app's own.
    #[must_use]
    pub fn plain(id: &str) -> Self {
        const SIZE: u32 = 1024;
        const HALF: f32 = 412.;
        const CORNER: f32 = 185.;
        const PALETTE: [[f32; 3]; 6] = [
            [59., 91., 219.],
            [12., 133., 153.],
            [47., 158., 68.],
            [232., 89., 12.],
            [194., 37., 92.],
            [103., 65., 217.],
        ];
        let color = PALETTE[id.bytes().map(usize::from).sum::<usize>() % PALETTE.len()];
        let center = SIZE as f32 / 2.;
        // 1 inside a shape and 0 outside, from the distance to its edge.
        let coverage = |distance: f32| (0.5 - distance).clamp(0., 1.);
        Self(RgbaImage::from_fn(SIZE, SIZE, |x, y| {
            let (x, y) = (x as f32 + 0.5 - center, y as f32 + 0.5 - center);
            let past = |along: f32| (along.abs() - HALF + CORNER).max(0.);
            let tile = coverage(past(x).hypot(past(y)) - CORNER);
            let ring = coverage((x.hypot(y) - 190.).abs() - 42.);
            let channel = |base: f32| ((base + (255. - base) * ring) * tile) as u8;
            Rgba([
                channel(color[0]),
                channel(color[1]),
                channel(color[2]),
                (255. * tile) as u8,
            ])
        }))
    }

    /// A PNG file of `size` by `size` pixels.
    pub fn png(&self, size: u32) -> Result<Vec<u8>> {
        self.canvas_png(size, size, size, false)
    }

    /// Places the unchanged-aspect logo on a canvas, optionally composited
    /// over white with an actual RGB PNG (iOS app icons cannot have alpha).
    pub(crate) fn canvas_png(
        &self,
        width: u32,
        height: u32,
        size: u32,
        opaque: bool,
    ) -> Result<Vec<u8>> {
        if size == 0 || size > width.min(height) || width > MAX_SIZE || height > MAX_SIZE {
            bail!("invalid icon canvas {width}×{height}, logo {size}");
        }
        let logo = if self.0.width() == size {
            self.0.clone()
        } else {
            imageops::resize(&self.0, size, size, imageops::FilterType::Lanczos3)
        };
        let mut canvas = if width == size && height == size {
            logo
        } else {
            let mut canvas = RgbaImage::new(width, height);
            imageops::replace(
                &mut canvas,
                &logo,
                i64::from((width - size) / 2),
                i64::from((height - size) / 2),
            );
            canvas
        };
        for pixel in canvas.pixels_mut() {
            let alpha = u16::from(pixel[3]);
            for channel in &mut pixel.0[..3] {
                *channel = if opaque {
                    (*channel).saturating_add((255 - alpha) as u8)
                } else {
                    (u16::from(*channel) * 255 / alpha.max(1)).min(255) as u8
                };
            }
            if opaque {
                pixel[3] = 255;
            }
        }
        let mut png = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png);
        if opaque {
            let rgb = image::DynamicImage::ImageRgba8(canvas).into_rgb8();
            encoder.write_image(rgb.as_raw(), width, height, ExtendedColorType::Rgb8)?;
        } else {
            encoder.write_image(canvas.as_raw(), width, height, ExtendedColorType::Rgba8)?;
        }
        Ok(png)
    }

    /// An `.icns` file, which macOS bundles have.
    pub fn icns(&self) -> Result<Vec<u8>> {
        // Sizes that are twice another are for displays with small pixels.
        // The 16 and 32 pixel ones of other displays need an older encoding,
        // so macOS scales these down for them.
        const TYPES: [(&[u8; 4], u32); 8] = [
            (b"ic11", 32),
            (b"ic12", 64),
            (b"ic07", 128),
            (b"ic13", 256),
            (b"ic08", 256),
            (b"ic14", 512),
            (b"ic09", 512),
            (b"ic10", 1024),
        ];
        let mut elements = Vec::new();
        for (kind, size) in TYPES {
            let png = self.png(size)?;
            append(&mut elements, kind, &png);
        }
        let mut file = Vec::new();
        append(&mut file, b"icns", &elements);
        Ok(file)
    }
}

/// Appends an element: its type, its length with this header, its contents.
fn append(file: &mut Vec<u8>, kind: &[u8; 4], contents: &[u8]) {
    let length = u32::try_from(contents.len() + 8).expect("an icon is smaller than 4 GiB");
    file.extend(kind);
    file.extend(length.to_be_bytes());
    file.extend(contents);
}
