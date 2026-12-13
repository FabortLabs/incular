//! Behavior tests for scaled decoding through the public provider APIs.

use std::sync::Arc;

use image::{
    ExtendedColorType, ImageEncoder,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
use incular_image::{
    ExactAssetImage, ImageConfiguration, ImageError, ImageHandle, ImageLoadState, ImageProvider,
    ImageResizeOptions, ImageSource, ImageStream, MemoryImage, ResizeImage, ResizeImagePolicy,
    clear_shared_memory_image_cache, shared_bundle_image_cache,
};

// Each 8x8 block has two bright columns. A center-point resize after a
// full decode sees dark pixels. A 1/8 IDCT returns the block's mean.
pub(super) fn stripes(w: u32, h: u32) -> Vec<u8> {
    let pixels: Vec<u8> = (0..w * h)
        .flat_map(|i| if i % w % 8 < 2 { [240, 80, 40] } else { [0; 3] })
        .collect();
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, 100)
        .write_image(&pixels, w, h, ExtendedColorType::Rgb8)
        .unwrap();
    bytes
}

fn ready(stream: ImageStream) -> ImageHandle {
    let ImageLoadState::Ready(image) = stream.state() else {
        panic!("expected ready image")
    };
    image
}

pub(super) fn check_mean(image: &ImageHandle) {
    assert_eq!(
        (image.decoded().width(), image.decoded().height()),
        (32, 16)
    );
    for pixel in image.decoded().pixels().chunks_exact(4) {
        for (actual, expected) in pixel.iter().zip([60, 20, 10, 255]) {
            assert!(actual.abs_diff(expected) <= 2, "color {pixel:?}");
        }
        assert_eq!(pixel[3], 255);
    }
}

#[test]
fn scaled_memory_variants_share_pixels_but_not_density_or_originals() {
    clear_shared_memory_image_cache();
    let cfg = ImageConfiguration::new().device_pixel_ratio(2.);
    let source = MemoryImage::new(stripes(256, 128));
    let small = ResizeImage::new(source.clone().scale(3.), Some(16), None).use_logical_size(true);
    let physical = ResizeImage::new(MemoryImage::new(stripes(256, 128)), Some(32), None);
    let first = ready(small.resolve(&cfg));
    check_mean(&first);
    assert_eq!(first.scale(), 3.);
    assert_eq!(first.source(), &ImageSource::Memory);
    assert!(source.resolve_cached(&cfg, None).is_none());
    let second = ready(physical.resolve(&cfg));
    assert_eq!(second.scale(), 1.);
    assert_eq!(second.id(), first.id());
    assert_eq!(
        ready(small.resolve_cached(&cfg, None).unwrap()).id(),
        first.id()
    );
    let original = ready(source.resolve(&cfg));
    assert_eq!(original.decoded().width(), 256);
    assert_ne!(original.id(), first.id());
    assert_eq!(ready(small.resolve(&cfg)).id(), first.id());
    assert!(source.evict());
    assert!(small.resolve_cached(&cfg, None).is_none());
    assert!(source.resolve_cached(&cfg, None).is_none());
    assert_ne!(ready(small.resolve(&cfg)).id(), first.id());
    clear_shared_memory_image_cache();
    assert!(small.resolve_cached(&cfg, None).is_none());
    check_mean(&first);
}

#[test]
fn bundle_and_file_use_scaled_decode_without_replacing_full_asset() {
    use incular_assets::{AssetBundle, AssetError};
    use incular_image::FileImage;
    struct Bundle(Arc<[u8]>);
    impl AssetBundle for Bundle {
        fn load(&self, _: &str) -> Result<Arc<[u8]>, AssetError> {
            Ok(self.0.clone())
        }
    }
    let bytes: Arc<[u8]> = stripes(256, 128).into();
    let cache = shared_bundle_image_cache();
    cache.clear();
    let asset = ExactAssetImage::new("photo.jpg")
        .bundle(Arc::new(Bundle(bytes.clone())))
        .scale(2.);
    let resized = ResizeImage::new(asset.clone(), Some(32), None);
    let first = resized.load().unwrap();
    check_mean(&first);
    assert_eq!(first.scale(), 2.);
    assert_eq!(first.source(), &ImageSource::Asset("photo.jpg".into()));
    assert_eq!(cache.retained(), (1, 32 * 16 * 4));
    assert_eq!(
        ready(resized.resolve(&ImageConfiguration::empty())).id(),
        first.id()
    );
    assert_eq!(asset.load().unwrap().decoded().width(), 256);
    cache.clear();
    let path = std::env::temp_dir().join(format!("incular-thumbnail-{}.jpg", std::process::id()));
    std::fs::write(&path, &bytes).unwrap();
    let file = ResizeImage::new(FileImage::new(&path).scale(2.), Some(32), None);
    let loaded = file.load();
    let resolved = file.resolve(&ImageConfiguration::empty());
    std::fs::remove_file(&path).unwrap();
    for image in [loaded.unwrap(), ready(resolved)] {
        check_mean(&image);
        assert_eq!(image.scale(), 2.);
        assert_eq!(image.source(), &ImageSource::FileSystem(path.clone()));
    }
}

#[test]
fn odd_dimensions_use_original_aspect_and_each_axis_must_fit() {
    let source = MemoryImage::new(stripes(257, 129));
    for (policy, width, height) in [
        (ResizeImagePolicy::Exact, Some(31), None),
        (ResizeImagePolicy::Fit, Some(31), Some(24)),
        (ResizeImagePolicy::Exact, Some(32), Some(57)),
        (ResizeImagePolicy::Exact, Some(64), Some(20)),
        (ResizeImagePolicy::Exact, Some(127), Some(65)),
    ] {
        let options = ImageResizeOptions {
            width,
            height,
            policy,
            ..Default::default()
        };
        let target = options
            .target_size((257, 129), &ImageConfiguration::empty())
            .unwrap();
        let image = ResizeImage::new(source.clone(), width, height)
            .policy(policy)
            .load()
            .unwrap();
        assert_eq!((image.decoded().width(), image.decoded().height()), target);
        assert!(
            image
                .decoded()
                .pixels()
                .chunks_exact(4)
                .all(|p| p[3] == 255)
        );
    }
}

fn ordinary(bytes: Vec<u8>, width: u32) {
    let source = MemoryImage::new(bytes);
    let full = source.load().unwrap();
    let opts = ImageResizeOptions {
        width: Some(width),
        allow_upscaling: true,
        ..Default::default()
    };
    let expected = opts.resize(full, &ImageConfiguration::empty()).unwrap();
    let actual = ResizeImage::new(source, Some(width), None)
        .allow_upscaling(true)
        .load()
        .unwrap();
    assert_eq!(actual.decoded(), expected.decoded());
}

#[test]
fn orientation_profiles_alpha_and_upscales_preserve_default_decoder() {
    let jpeg = stripes(256, 128);
    for orientation in [1, 6, 9] {
        let mut bytes = jpeg.clone();
        let mut exif=b"\xff\xe1\0\x22Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x01\0\0\0\0\0\0\0".to_vec();
        exif[28] = orientation;
        bytes.splice(2..2, exif);
        if orientation == 1 {
            check_mean(
                &ResizeImage::new(MemoryImage::new(bytes), Some(32), None)
                    .load()
                    .unwrap(),
            );
        } else {
            ordinary(bytes, 32);
        }
    }
    let mut profile = jpeg.clone();
    profile.splice(2..2, b"\xff\xe2\0\x10ICC_PROFILE\0\x01\x01".iter().copied());
    ordinary(profile, 32);
    ordinary(jpeg.clone(), 240);
    ordinary(jpeg, 300);
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(
            &[255, 0, 0, 0, 0, 100, 200, 128].repeat(32 * 16),
            64,
            16,
            ExtendedColorType::Rgba8,
        )
        .unwrap();
    ordinary(png, 8);
}

#[test]
fn small_target_never_relaxes_source_limits() {
    for (width, height) in [(16385u16, 128u16), (9000, 9000)] {
        let mut bytes = stripes(256, 128);
        let sof = bytes.windows(2).position(|m| m == [255, 192]).unwrap();
        bytes[sof + 5..sof + 7].copy_from_slice(&height.to_be_bytes());
        bytes[sof + 7..sof + 9].copy_from_slice(&width.to_be_bytes());
        let provider = MemoryImage::new(bytes);
        let full = provider.load().unwrap_err();
        assert!(matches!(full, ImageError::DecodeTooLarge { .. }));
        assert_eq!(
            ResizeImage::new(provider, Some(16), None)
                .load()
                .unwrap_err(),
            full
        );
    }
}
