#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::{Constraints, EdgeInsets, TextDirection};
use incular_core::{Size, time::Instant};
use incular_image::ImageHandle;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BoxDecoration, Container, DecorationImage, ImageRepeat, Padding, RepaintBoundary, Wrap,
    internal::WidgetTree,
};

fn repeated(rgba: [u8; 4]) -> DecorationImage {
    let mut image = DecorationImage::new(ImageHandle::from_rgba8(1, 1, rgba.to_vec()).unwrap());
    image.repeat = ImageRepeat::Repeat;
    image
}

fn lerp(a: &DecorationImage, b: &DecorationImage, t: f32) -> DecorationImage {
    DecorationImage::lerp_optional(Some(a), Some(b), t).unwrap()
}

#[test]
fn repeated_red_green_and_nested_green_crossfades_match_flutter_pixels() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for decoration image readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let green = repeated([0, 255, 0, 255]);
    let red = repeated([255, 0, 0, 255]);
    let mut images = vec![green.clone()];
    for t in [0., 0.1, 0.2, 0.5, 0.8, 0.9, 1.] {
        images.push(lerp(&green, &red, t));
    }
    images.push(red);
    for (reverse_first, reverse_second) in
        [(false, false), (true, false), (false, true), (true, true)]
    {
        for step in 0..8 {
            let t = step as f32 / 8.;
            let first = lerp(
                &green.clone(),
                &green.clone(),
                if reverse_first { 1. - t } else { t },
            );
            let second = lerp(
                &green.clone(),
                &green.clone(),
                if reverse_second { 1. - t } else { t },
            );
            images.push(lerp(&first, &second, t));
        }
    }
    assert_eq!(images.len(), 41);
    let cells = images.into_iter().map(|image| {
        Padding::new(
            EdgeInsets::all(2.),
            Container::new()
                .width(20.)
                .height(20.)
                .decoration(BoxDecoration::new().image(image)),
        )
    });
    let mut tree = WidgetTree::new();
    let boundary = tree
        .mount(RepaintBoundary::new(Wrap::new(cells).text_direction(TextDirection::Ltr)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(792., 48.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((frame.width, frame.height), (792, 48));

    let expected = miniz_oxide::inflate::decompress_to_vec_zlib(include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/decoration-image-lerp-0.rgba.zlib"
    )).expect("the 792×48 frame captured from the pinned original");
    assert_eq!(expected.len(), frame.rgba8.len());
    let mut count = 0;
    let mut examples = Vec::new();
    for (index, (wanted, actual)) in expected
        .chunks_exact(4)
        .zip(frame.rgba8.chunks_exact(4))
        .enumerate()
    {
        if actual.iter().zip(wanted).any(|(&a, &b)| a.abs_diff(b) > 1) {
            count += 1;
            if examples.len() < 12 {
                examples.push((index % 792, index / 792, wanted, actual));
            }
        }
    }
    assert_eq!(count, 0, "mismatched pixels: {examples:?}");
}
