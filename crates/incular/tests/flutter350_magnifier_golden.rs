//! Pinned Flutter 3.50.0, widgets/magnifier_test.dart:45.
#![cfg(all(
    any(target_os = "linux", target_os = "windows"),
    feature = "vulkan",
    debug_assertions
))]

use incular_config::{Clip, Constraints, StackFit};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_image::ImageHandle;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BoxShadow, ColoredBox, MagnifierDecoration, Positioned, RawMagnifier, RepaintBoundary,
    SizedBox, Stack, Widget, internal::WidgetTree,
};

const REFERENCE: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/widgets.magnifier.styled.png"
);

fn scene() -> Widget {
    let magnifier = RawMagnifier::new(Size::new(100., 100.))
        .magnification_scale(2.)
        .focal_point_offset(Offset::new(50., 50.))
        .clip_behavior(Clip::HardEdge)
        .decoration(MagnifierDecoration {
            opacity: 0.5,
            shadows: vec![BoxShadow::new(
                Color::rgba(255, 255, 0, 255),
                Offset::new(5., 5.),
                10.,
                10.,
            )],
            ..MagnifierDecoration::default()
        });
    ColoredBox::new(
        Color::rgba(0, 0, 255, 255),
        Stack::new([
            Positioned::new(ColoredBox::new(Color::BLACK, SizedBox::square(75.)))
                .left(250.)
                .top(250.),
            Positioned::new(magnifier).left(200.).top(200.),
        ])
        .fit(StackFit::Expand),
    )
    .into()
}

#[test]
fn styled_raw_magnifier_samples_the_backdrop_and_clips_the_shadow() {
    let mut tree = WidgetTree::new();
    // AutomatedTestWidgetsFlutterBinding disables the shadow mask filter.
    tree.set_debug_disable_box_shadow_blur(true);
    let boundary = tree.mount(RepaintBoundary::new(scene()).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let recording = tree
        .record_repaint_boundary_for_image(boundary, 3.)
        .unwrap();

    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = executor.block_on(WgpuRenderer::new_headless()).unwrap();
    let image = renderer.capture_layer_image(&recording).unwrap();
    let expected = ImageHandle::from_bytes(REFERENCE).unwrap();
    let expected = expected.decoded();
    assert_eq!((image.width, image.height), (2400, 1800));
    assert_eq!((expected.width(), expected.height()), (2400, 1800));

    let sample = |source: &[u8], x: usize, y: usize| -> [u8; 4] {
        let i = ((3 * y + 1) * 2400 + 3 * x + 1) * 4;
        source[i..i + 4].try_into().unwrap()
    };
    // Shadow over blue, shadow over black, the original black box and
    // background outside the magnifier must match exactly.
    for (x, y, rgba) in [
        (0, 0, [0, 0, 255, 255]),
        (190, 250, [0, 0, 255, 255]),
        (195, 250, [128, 128, 127, 255]),
        (250, 250, [0, 0, 0, 255]),
        (275, 275, [0, 0, 0, 255]),
        (300, 300, [128, 128, 0, 255]),
        (304, 240, [128, 128, 127, 255]),
        (320, 320, [0, 0, 0, 255]),
        (325, 325, [0, 0, 255, 255]),
    ] {
        assert_eq!(sample(expected.pixels(), x, y), rgba);
        assert_eq!(sample(&image.rgba8, x, y), rgba, "{x},{y}");
    }
    assert_eq!(sample(expected.pixels(), 225, 225), [0, 0, 126, 255]);

    let mut byte_differences = 0usize;
    let mut banner_differences = 0usize;
    for (index, (actual, expected)) in image
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.pixels().as_chunks::<4>().0.iter())
        .enumerate()
    {
        let (x, y) = (index % 2400, index / 2400);
        if actual == expected {
            continue;
        }
        if x >= 2230 && y < 170 {
            // Flutter's TestWidgetsApp includes the host debug banner.
            // Incular renders the equivalent content tree without it.
            banner_differences += 1;
            continue;
        }
        assert!(
            (600..900).contains(&x)
                && (600..900).contains(&y)
                && actual[0..2] == expected[0..2]
                && actual[3] == expected[3]
                && actual[2].abs_diff(expected[2]) == 1,
            "at ({x},{y}): wgpu {actual:?}, Flutter {expected:?}"
        );
        byte_differences += 1;
    }
    eprintln!(
        "Magnifier: {byte_differences} one-byte blue-channel differences; {banner_differences} host banner pixels"
    );
}
