//! Actual wgpu pixels for the original 800 × 600 affine widget geometry.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::f32::consts::{FRAC_PI_2, PI};

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Offset, Size, Transform as Matrix};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Center, ClipRect, ColoredBox, Directionality, Positioned, RepaintBoundary, SizedBox, Stack,
    Transform, Widget, internal::WidgetTree,
};

type Rectangles = [[f32; 4]; 3];
const COLORS: [Color; 3] = [
    Color::from_argb32(0xffff0000),
    Color::from_argb32(0xff00ff00),
    Color::from_argb32(0xff0000ff),
];
const FULL: Rectangles = [
    [220., 170., 48., 32.],
    [460., 290., 80., 40.],
    [330., 400., 52., 40.],
];
const HALF_SOURCE: Rectangles = [
    [40., 36., 48., 32.],
    [208., 100., 80., 40.],
    [282., 192., 40., 26.],
];

fn markers(rects: Rectangles) -> Widget {
    RepaintBoundary::new(
        Stack::new(rects.into_iter().zip(COLORS).map(|([x, y, w, h], color)| {
            Positioned::new(ColoredBox::new(color, SizedBox::expand()))
                .left(x)
                .top(y)
                .width(w)
                .height(h)
        }))
        .alignment(Alignment::TOP_LEFT),
    )
    .into()
}

#[test]
fn real_affine_pixels_follow_the_original_quarter_turns_and_offsets() {
    let required = std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_some();
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if !required => {
            eprintln!("No wgpu renderer for affine pixels: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let full = markers(FULL);
    let half = Center::new(
        SizedBox::new()
            .width(400.)
            .height(300.)
            .child(ClipRect::new(Transform::new(
                Matrix::scale(0.5),
                markers(HALF_SOURCE),
            ))),
    );
    let cases: [(&str, Widget, Rectangles); 6] = [
        ("0", Transform::rotation(0., full.clone()).into(), FULL),
        (
            "90",
            Transform::rotation(FRAC_PI_2, full.clone()).into(),
            [
                [498., 120., 32., 48.],
                [370., 360., 40., 80.],
                [260., 230., 40., 52.],
            ],
        ),
        (
            "180",
            Transform::rotation(PI, full.clone()).into(),
            [
                [532., 398., 48., 32.],
                [260., 270., 80., 40.],
                [418., 160., 52., 40.],
            ],
        ),
        (
            "270",
            Transform::rotation(3. * FRAC_PI_2, full.clone()).into(),
            [
                [270., 432., 32., 48.],
                [390., 160., 40., 80.],
                [500., 318., 40., 52.],
            ],
        ),
        (
            "translation",
            Transform::translation(Offset::new(100., 50.), full).into(),
            [
                [320., 220., 48., 32.],
                [560., 340., 80., 40.],
                [430., 450., 52., 40.],
            ],
        ),
        (
            "clipped half scale",
            half.into(),
            [
                [220., 168., 24., 16.],
                [304., 200., 40., 20.],
                [341., 246., 20., 13.],
            ],
        ),
    ];
    let limits = Constraints::tight(Size::new(800., 600.));
    for (name, child, expected) in cases {
        let scene = RepaintBoundary::new(Directionality::new(TextDirection::Ltr, child));
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene.into()).unwrap();
        tree.layout(limits).unwrap();
        let _ = tree.paint();
        let capture = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let image = renderer.capture_layer_image(&capture).unwrap();
        assert_eq!((image.width, image.height), (800, 600));
        for (i, pixel) in image.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let x = (i % 800) as f32 + 0.5;
            let y = (i / 800) as f32 + 0.5;
            let color = expected
                .iter()
                .zip(COLORS)
                .find_map(|(&[left, top, w, h], color)| {
                    (x >= left && x < left + w && y >= top && y < top + h).then_some(color)
                })
                .unwrap_or(Color::TRANSPARENT);
            assert_eq!(
                pixel,
                &[color.red, color.green, color.blue, color.alpha],
                "{name} at {x},{y}"
            );
        }
    }
}
