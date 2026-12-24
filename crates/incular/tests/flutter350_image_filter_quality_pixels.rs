//! Pinned widgets/image_filter_quality_test.dart using production WGPU readback.
#![cfg(all(any(target_os = "linux", target_os = "windows"), feature = "vulkan"))]

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Size, time::Instant};
use incular_image::ImageHandle;
use incular_rendering::{FilterQuality, ImageSampling, PaintCommand};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{Image, RepaintBoundary, internal::WidgetTree};

const FIXTURE: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/image_filter_quality_original/diagonal.png"
);
const DEFAULT: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/image_filter_quality_original/default.png"
);
const HIGH: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/image_filter_quality_original/high.png"
);
const NONE: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/image_filter_quality_original/none.png"
);

fn renderer() -> WgpuRenderer {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    io.block_on(WgpuRenderer::new_headless())
        .expect("Vulkan WGPU for reference image readback")
}

fn frame(
    renderer: &mut WgpuRenderer,
    quality: Option<FilterQuality>,
    logical: u32,
    ratio: u32,
) -> (ImageSampling, Vec<u8>) {
    let image = Image::memory(FIXTURE);
    let image = if let Some(quality) = quality {
        image.filter_quality(quality)
    } else {
        image
    };
    let mut tree = WidgetTree::new();
    let viewport = Size::new(logical as f32, logical as f32);
    let physical = logical * ratio;
    let _ = tree.set_environment(RuntimeEnvironment {
        viewport,
        physical_width: physical,
        physical_height: physical,
        scale_factor: f64::from(ratio),
        ..Default::default()
    });
    let root = tree.mount(RepaintBoundary::new(image).into()).unwrap();
    tree.layout(Constraints::tight(viewport)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let retained = tree
        .record_repaint_boundary_for_image(root, f64::from(ratio))
        .unwrap();
    let sampling = retained
        .display_list()
        .expanded()
        .commands()
        .iter()
        .find_map(|op| match op {
            PaintCommand::Image {
                image, sampling, ..
            } if image.decoded().width() == 3 => Some(*sampling),
            _ => None,
        })
        .expect("mounted memory provider must emit its actual image");
    let native = renderer.capture_layer_image(&retained).unwrap();
    assert_eq!((native.width, native.height), (physical, physical));
    (sampling, native.rgba8)
}

fn compare(quality: Option<FilterQuality>, expected_sampling: ImageSampling, reference: &[u8]) {
    let (sampling, actual) = frame(&mut renderer(), quality, 3, 3);
    let image = ImageHandle::from_bytes(reference).unwrap();
    let expected = image.decoded();
    assert_eq!((expected.width(), expected.height()), (9, 9));
    let first = actual
        .iter()
        .zip(expected.pixels().iter())
        // A graphics card filters in steps of 1/256, so a byte may be one off.
        .position(|(a, b)| a.abs_diff(*b) > 1);
    if let Some(first) = first {
        let max = actual
            .iter()
            .zip(expected.pixels().iter())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        let count = actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.pixels().as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        panic!(
            "{quality:?} first byte mismatch at {first}: native {}, pinned {}; maximum channel delta {max}; {count} pixels differ",
            actual[first],
            expected.pixels()[first]
        );
    }
    assert_eq!(actual.len(), expected.pixels().len());
    assert_eq!(sampling, expected_sampling);
}

#[test]
fn omitted_image_quality_uses_medium_and_matches_the_original_pixels() {
    compare(None, ImageSampling::LinearMipmap, DEFAULT);
}

#[test]
fn high_image_quality_matches_the_original_cubic_filter_pixels() {
    compare(Some(FilterQuality::High), ImageSampling::MatrixCubic, HIGH);
}

#[test]
fn no_image_filtering_matches_the_original_nearest_pixels() {
    compare(Some(FilterQuality::None), ImageSampling::Nearest, NONE);
}

#[test]
fn default_minification_uses_the_mipmap_path_not_the_low_quality_center_texel() {
    let mut renderer = renderer();
    let (default_sampling, default) = frame(&mut renderer, None, 1, 1);
    let (_, medium) = frame(&mut renderer, Some(FilterQuality::Medium), 1, 1);
    let (_, low) = frame(&mut renderer, Some(FilterQuality::Low), 1, 1);
    assert_eq!(low, [0, 0, 0, 255], "explicit Low samples the center texel");
    assert_eq!(medium, [159, 159, 159, 255], "pinned Flutter medium result");
    assert_eq!(default, medium);
    assert_eq!(default_sampling, ImageSampling::LinearMipmap);
}
