//! Resizing rounds without calling `f32::round`. These tests compare it with
//! the plain definition of the filter, byte for byte.

use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use incular_image::{
    ImageConfiguration, ImageHandle, ImageProvider, ImageResizeOptions, MemoryImage, ResizeImage,
};

/// Where an output index samples the source: two neighbours and the weight of
/// the second.
fn sample(index: u32, source: u32, target: u32) -> (usize, usize, f32) {
    let position = ((f64::from(index) + 0.5) * f64::from(source) / f64::from(target) - 0.5)
        .clamp(0.0, f64::from(source - 1));
    let low = position as usize;
    (
        low,
        (low + 1).min(source as usize - 1),
        (position - low as f64) as f32,
    )
}

/// Bilinear filtering in premultiplied space, one channel at a time.
fn reference(input: &[u8], source: (u32, u32), target: (u32, u32)) -> Vec<u8> {
    let texel =
        |x: usize, y: usize| -> [u8; 4] { input.as_chunks::<4>().0[y * source.0 as usize + x] };
    let mut output = Vec::new();
    for row in 0..target.1 {
        let (top, bottom, down) = sample(row, source.1, target.1);
        for column in 0..target.0 {
            let (left, right, across) = sample(column, source.0, target.0);
            let mut sum = [0.0_f32; 4];
            for (pixel, weight) in [
                (texel(left, top), (1.0 - across) * (1.0 - down)),
                (texel(right, top), across * (1.0 - down)),
                (texel(left, bottom), (1.0 - across) * down),
                (texel(right, bottom), across * down),
            ] {
                let alpha = f32::from(pixel[3]) * weight;
                for channel in 0..3 {
                    sum[channel] += f32::from(pixel[channel]) * alpha;
                }
                sum[3] += alpha;
            }
            let alpha = sum[3].round() as u8;
            if alpha == 0 {
                output.extend([0; 4]);
            } else {
                output.extend([0, 1, 2].map(|c| (sum[c] / sum[3]).round() as u8));
                output.push(alpha);
            }
        }
    }
    output
}

fn check(pixels: &[u8], source: (u32, u32), target: (u32, u32)) {
    let image = ImageHandle::from_rgba8(source.0, source.1, pixels.to_vec()).unwrap();
    let options = ImageResizeOptions {
        width: Some(target.0),
        height: Some(target.1),
        allow_upscaling: true,
        ..Default::default()
    };
    let resized = options.resize(image, &ImageConfiguration::empty()).unwrap();
    // An image that already has the size is returned as it is.
    let expected = if source == target {
        pixels.to_vec()
    } else {
        reference(pixels, source, target)
    };
    assert!(
        **resized.decoded().pixels() == *expected,
        "{source:?} to {target:?}"
    );
}

/// Pixels with every kind of alpha the filter treats differently.
fn pixels(count: u32) -> Vec<u8> {
    let mut state = 0x9e37_79b9_u32;
    (0..count)
        .flat_map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let [r, g, b, a] = state.to_le_bytes();
            [
                r,
                g,
                b,
                [0, 1, 2, 127, 254, 255, 255, a][(state >> 9) as usize % 8],
            ]
        })
        .collect()
}

#[test]
fn every_size_and_alpha_matches_the_plain_filter() {
    let source = (29, 23);
    let input = pixels(source.0 * source.1);
    for width in 1..=41 {
        for height in [1, 7, 23, 31] {
            check(&input, source, (width, height));
        }
    }
    for source in [(1, 1), (1, 9), (9, 1), (2, 2), (64, 3)] {
        for target in [(1, 2), (8, 8), (17, 5), (64, 64)] {
            check(&pixels(source.0 * source.1), source, target);
        }
    }
}

/// Averages of two neighbours end in exactly one half for every odd sum, the
/// only values where rounding to even would differ.
#[test]
fn halves_round_up_for_every_byte() {
    for step in [1_u8, 3, 101] {
        let input: Vec<u8> = (0..=255_u8)
            .flat_map(|value| [value, value.saturating_add(step)])
            .flat_map(|value| [value, 255 - value, value / 2, 255])
            .collect();
        check(&input, (512, 1), (256, 1));
        let alpha: Vec<u8> = (0..=255_u8)
            .flat_map(|value| [value, value.saturating_add(step)])
            .flat_map(|value| [200, 100, 7, value])
            .collect();
        check(&alpha, (512, 1), (256, 1));
    }
}

#[test]
fn streamed_rows_match_the_plain_filter() {
    let (source, target) = ((61, 47), (27, 19));
    let input = pixels(source.0 * source.1);
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&input, source.0, source.1, ExtendedColorType::Rgba8)
        .unwrap();
    let image = ResizeImage::new(MemoryImage::new(png), Some(target.0), Some(target.1))
        .load()
        .unwrap();
    assert!(**image.decoded().pixels() == *reference(&input, source, target));
}
