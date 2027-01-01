//! The app's icon in the sizes and files each system wants.

use crate::config::{AppConfig, FILE_NAME};
use anyhow::{Context, Result, bail};
use image::{ExtendedColorType, ImageEncoder as _, Rgba, RgbaImage, imageops};
use std::path::Path;

/// The smallest picture that is sharp everywhere: Finder and app stores show
/// icons this large.
const MIN_SIZE: u32 = 512;

/// A square picture, with its colors multiplied by their opacity so that
/// resizing doesn't bleed the color of transparent pixels into the edges.
#[derive(Clone, Debug)]
pub struct Icon(RgbaImage);

impl Icon {
    /// `[package] icon` from beside `Incular.toml` in `dir`, or a plain tile.
    pub fn load(config: &AppConfig, dir: &Path) -> Result<Self> {
        let Some(path) = &config.package.icon else {
            eprintln!(
                "note: the app gets a plain icon; name a square PNG of {MIN_SIZE} pixels or more \
                 as `icon` under [package] in {FILE_NAME}"
            );
            return Ok(Self::plain(&config.id));
        };
        let path = dir.join(path);
        let bytes = std::fs::read(&path)
            .with_context(|| format!("package.icon: cannot read {}", path.display()))?;
        Self::from_png(&bytes).with_context(|| format!("package.icon: {}", path.display()))
    }

    /// Reads a PNG file's contents.
    pub fn from_png(bytes: &[u8]) -> Result<Self> {
        let mut image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            .context("is not a PNG picture")?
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
        let mut image = if self.0.width() == size {
            self.0.clone()
        } else {
            imageops::resize(&self.0, size, size, imageops::FilterType::Lanczos3)
        };
        for pixel in image.pixels_mut() {
            let alpha = u16::from(pixel[3]).max(1);
            for channel in &mut pixel.0[..3] {
                *channel = (u16::from(*channel) * 255 / alpha).min(255) as u8;
            }
        }
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(image.as_raw(), size, size, ExtendedColorType::Rgba8)
            .context("cannot write the icon as PNG")?;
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
