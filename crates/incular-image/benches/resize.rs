//! Resizing decoded pixels: a thumbnail of an RGBA photo with and without
//! transparency, a list avatar, an enlargement, and a PNG reduced while it is
//! decoded.
use criterion::{Criterion, criterion_group, criterion_main};
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use incular_image::{
    ImageConfiguration, ImageHandle, ImageProvider, ImageResizeOptions, MemoryImage, ResizeImage,
};
use std::hint::black_box;

/// Pixels without a pattern the branch predictor could learn.
fn noise(width: u32, height: u32, opaque: bool) -> Vec<u8> {
    let mut state = 1_u32;
    (0..width * height)
        .flat_map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let [r, g, b, a] = state.to_le_bytes();
            [r, g, b, if opaque { 255 } else { a }]
        })
        .collect()
}

fn bench(c: &mut Criterion) {
    let configuration = ImageConfiguration::empty();
    for (name, source, target, opaque) in [
        ("rgba/2000x1500_to_640x480", (2000, 1500), 640, true),
        ("rgba_alpha/2000x1500_to_640x480", (2000, 1500), 640, false),
        ("rgba/256x256_to_44x44", (256, 256), 44, true),
        ("rgba/320x240_to_1280x960", (320, 240), 1280, true),
    ] {
        let pixels = noise(source.0, source.1, opaque);
        let image = ImageHandle::from_rgba8(source.0, source.1, pixels).expect("valid image");
        let options = ImageResizeOptions {
            width: Some(target),
            allow_upscaling: true,
            ..Default::default()
        };
        c.bench_function(name, |b| {
            b.iter(|| options.resize(black_box(image.clone()), &configuration))
        });
    }

    let (width, height) = (1024, 768);
    let rgb: Vec<u8> = (0..height)
        .flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, (x ^ y) as u8]))
        .collect();
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&rgb, width, height, ExtendedColorType::Rgb8)
        .expect("in-memory PNG");
    let png = ResizeImage::new(MemoryImage::new(png), Some(320), None);
    c.bench_function("png_rgb/1024x768_to_320x240", |b| {
        b.iter(|| png.load().expect("valid PNG"))
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
