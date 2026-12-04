#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_rendering::ImageFilter;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BackdropFilter, ClipRect, ColoredBox, Directionality, Positioned, RepaintBoundary, SizedBox, Stack,
    StackFit, Widget, internal::WidgetTree,
};

#[test]
fn backdrop_morphology_samples_the_backdrop_then_clips_the_new_result() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let extent = Size::new(16., 14.);
    for dilate in [true, false] {
        let filter = if dilate {
            ImageFilter::dilate(2., 1.)
        } else {
            ImageFilter::erode(2., 1.)
        };
        let filter = BackdropFilter::image_filter(filter, SizedBox::new()).unwrap();
        let root = Stack::new([
            Widget::box_(extent, Color::BLACK),
            Positioned::new(Widget::box_(
                Size::new(8., 6.),
                Color::from_argb32(0xffff0000),
            ))
            .left(4.)
            .top(4.)
            .width(8.)
            .height(6.)
            .into(),
            Positioned::new(ClipRect::new(filter))
                .left(8.)
                .top(2.)
                .width(7.)
                .height(10.)
                .into(),
        ])
        .fit(StackFit::Expand);
        let mut tree = WidgetTree::new();
        let boundary = tree
            .mount(RepaintBoundary::new(Directionality::new(TextDirection::Ltr, root)).into())
            .unwrap();
        tree.layout(Constraints::tight(extent)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let capture = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&capture).unwrap();
        assert_eq!((frame.width, frame.height), (16, 14));
        for y in 0..14 {
            for x in 0..16 {
                let apply_filter = (8..15).contains(&x) && (2..12).contains(&y);
                let reach = if apply_filter {
                    if dilate { 1 } else { -1 }
                } else {
                    0
                };
                let expected = if (4 - 2 * reach..12 + 2 * reach).contains(&x)
                    && (4 - reach..10 + reach).contains(&y)
                {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 0, 255]
                };
                let i = ((y * 16 + x) * 4) as usize;
                assert_eq!(frame.rgba8[i..i + 4], expected, "({x},{y}) dilate={dilate}");
            }
        }
    }
}

#[test]
fn rotated_backdrop_dilation_keeps_the_filter_axes() {
    use incular_core::{Offset, Transform as Affine};
    use incular_widgets::Transform;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let extent = Size::new(40., 40.);
    let rotation = Affine::rotation(std::f32::consts::FRAC_PI_4);
    let rotate_about = |x, y| {
        Affine::translation(Offset::new(x, y))
            .then(rotation)
            .then(Affine::translation(Offset::new(-x, -y)))
    };
    for enabled in [false, true] {
        let filter = BackdropFilter::image_filter(ImageFilter::dilate(5., 0.24), SizedBox::new())
            .unwrap()
            .enabled(enabled);
        let root = Stack::new([
            Widget::box_(extent, Color::BLACK),
            Positioned::new(Transform::new(
                rotate_about(5., 3.),
                Widget::box_(Size::new(10., 6.), Color::from_argb32(0xffff0000)),
            ))
            .left(15.)
            .top(17.)
            .width(10.)
            .height(6.)
            .into(),
            Transform::new(rotate_about(20., 20.), filter).into(),
        ])
        .fit(StackFit::Expand);
        let mut tree = WidgetTree::new();
        let boundary = tree
            .mount(RepaintBoundary::new(Directionality::new(TextDirection::Ltr, root)).into())
            .unwrap();
        tree.layout(Constraints::tight(extent)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let capture = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&capture).unwrap();
        assert_eq!((frame.width, frame.height), (40, 40));
        let samples = [
            (20, 20),
            (25, 25),
            (26, 26),
            (27, 27),
            (25, 15),
            (20, 26),
            (26, 20),
            (13, 13),
        ]
        .map(|(x, y)| frame.rgba8[(y * 40 + x) * 4]);
        let expected = if enabled {
            [255_u8, 255, 234, 41, 0, 16, 13, 234]
        } else {
            [255, 0, 0, 0, 0, 0, 0, 0]
        };
        for (sample, (actual, expected)) in samples.into_iter().zip(expected).enumerate() {
            let tolerance = if expected == 0 || expected == 255 {
                0
            } else {
                10
            };
            assert!(
                actual.abs_diff(expected) <= tolerance,
                "enabled={enabled} sample {sample}: Flutter red={expected}, native={actual}",
            );
        }
    }
}

fn source_backdrop_frame(mode: incular_rendering::BlendMode) -> Result<Vec<u8>, String> {
    use incular_rendering::ColorFilter;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let colored = |argb| ColoredBox::empty(Color::from_argb32(argb));
    let filter = ColorFilter::mode(
        Color::from_argb32(0x80ff0000),
        incular_rendering::BlendMode::Src,
    )
    .unwrap();
    let filter_child = Stack::new([Positioned::new(colored(0xff00ff00))
        .left(4.)
        .top(3.)
        .width(3.)
        .height(4.)]);
    let effect = BackdropFilter::image_filter(ImageFilter::color(filter), filter_child)
        .unwrap()
        .blend_mode(mode);
    let root = Stack::new([
        Widget::from(colored(0xff0000ff)),
        Positioned::new(ClipRect::new(effect))
            .left(3.)
            .top(3.)
            .width(10.)
            .height(10.)
            .into(),
    ])
    .fit(StackFit::Expand);
    let mut tree = WidgetTree::new();
    let boundary = tree
        .mount(RepaintBoundary::new(Directionality::new(TextDirection::Ltr, root)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(16., 16.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let view = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    renderer.capture_layer_image(&view).map(|frame| frame.rgba8)
}

const SOURCE_BACKDROP_REFERENCE: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/backdrop-source-layer/layers.rgba"
);

#[test]
fn backdrop_source_over_composites_parent_alpha_once() {
    let image = source_backdrop_frame(incular_rendering::BlendMode::SrcOver).unwrap();
    assert_eq!(image, SOURCE_BACKDROP_REFERENCE[..1024]);
}

#[test]
#[ignore = "wgpu must isolate filtered backdrop and child for BlendMode::Src"]
fn backdrop_source_replaces_the_whole_filtered_group() {
    let image = source_backdrop_frame(incular_rendering::BlendMode::Src).unwrap();
    assert_eq!(image, SOURCE_BACKDROP_REFERENCE[1024..]);
}
