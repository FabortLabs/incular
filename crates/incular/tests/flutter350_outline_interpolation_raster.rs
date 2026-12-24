//! Reciprocal outlined-shape interpolation through retained wgpu painting.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use incular_widgets::{
    BorderSide, BorderStyle, CircleBorder, ColoredBox, DecoratedShapeBox, Directionality,
    LinearBorder, LinearBorderEdge, OvalBorder, Positioned, RepaintBoundary,
    RoundedRectangleBorder, ShapeDecoration, SizedBox, Stack, StadiumBorder, StarBorder,
    internal::WidgetTree,
};

const SIZE: Size = Size {
    width: 320.,
    height: 280.,
};
const FILL: Color = Color::from_argb32(0xffff0000);

fn capture(renderer: &mut WgpuRenderer, reverse: bool, size: Size, ratio: u32) -> CapturedFrame {
    let borders = [
        ShapeDecoration::new(RoundedRectangleBorder::default()).color(FILL),
        ShapeDecoration::new(StadiumBorder::default()).color(FILL),
        ShapeDecoration::new(CircleBorder::default()).color(FILL),
        ShapeDecoration::new(OvalBorder::default()).color(FILL),
        ShapeDecoration::new(StarBorder::default()).color(FILL),
    ];
    let grid = Stack::new((0..25).map(|i| {
        let (row, col) = (i / 5, i % 5);
        let (a, b, t) = if reverse {
            (col, row, 0.75)
        } else {
            (row, col, 0.25)
        };
        let shape =
            ShapeDecoration::lerp_optional(Some(&borders[a]), Some(&borders[b]), t).unwrap();
        Positioned::new(DecoratedShapeBox::new(
            shape.into_owned(),
            SizedBox::from_size(size),
        ))
        .left(col as f32 * 64. + (64. - size.width) * 0.5)
        .top(row as f32 * 56. + (56. - size.height) * 0.5)
    }));
    let mut tree = WidgetTree::new();
    let boundary = tree
        .mount(RepaintBoundary::new(ColoredBox::new(Color::WHITE, grid)).into())
        .unwrap();
    tree.layout(Constraints::tight(SIZE)).unwrap();
    let _ = tree.paint();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, f64::from(ratio))
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

#[test]
fn a_mounted_linear_border_never_leaves_an_endpoint_line_in_the_middle() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let ink = Color::rgba(28, 230, 71, 255);
    let top = ShapeDecoration::new(LinearBorder {
        side: BorderSide::new(ink, 2., BorderStyle::Solid),
        top: Some(LinearBorderEdge::default()),
        ..LinearBorder::NONE
    });
    let bottom = ShapeDecoration::new(LinearBorder {
        side: BorderSide::new(ink, 6., BorderStyle::Solid),
        bottom: Some(LinearBorderEdge::default()),
        ..LinearBorder::NONE
    });
    let size = Size::new(100., 60.);
    let mut previous = None;
    for (from, to, t) in [(&top, &bottom, 0.25), (&bottom, &top, 0.75)] {
        let shape = ShapeDecoration::lerp_optional(Some(from), Some(to), t)
            .unwrap()
            .into_owned();
        let mut tree = WidgetTree::new();
        let boundary = tree
            .mount(
                RepaintBoundary::new(Directionality::new(
                    TextDirection::Ltr,
                    ColoredBox::new(
                        Color::WHITE,
                        DecoratedShapeBox::new(shape, SizedBox::from_size(size)),
                    ),
                ))
                .into(),
            )
            .unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 2.)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (200, 120));
        // At 2× all four half-logical-pixel endpoints land on device pixels.
        for (index, pixel) in image.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (index % 200, index / 200);
            let painted = (y < 6 && (25..175).contains(&x)) || (y >= 114 && (75..125).contains(&x));
            assert_eq!(
                pixel,
                if painted {
                    &[28, 230, 71, 255]
                } else {
                    &[255; 4]
                },
                "pixel ({x}, {y})"
            );
        }
        if let Some(previous) = &previous {
            assert_eq!(&image.rgba8, previous);
        }
        previous = Some(image.rgba8);
    }
}

#[test]
fn reversing_endpoints_preserves_all_outlines_and_default_no_stroke() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No headless wgpu renderer: {error}");
            return;
        }
        Err(error) => panic!("Required headless wgpu renderer unavailable: {error}"),
    };
    for size in [Size::new(48., 28.), Size::new(26., 44.)] {
        for ratio in [1, 2] {
            let a = capture(&mut renderer, false, size, ratio);
            let b = capture(&mut renderer, true, size, ratio);
            assert_eq!((a.width, a.height), (320 * ratio, 280 * ratio));
            assert_eq!((a.width, a.height), (b.width, b.height));
            let pixel = |bytes: &[u8], x: u32, y: u32| -> [u8; 4] {
                let at = (4 * (y * a.width + x)) as usize;
                bytes[at..at + 4].try_into().unwrap()
            };
            for y in 0..a.height {
                for x in 0..a.width {
                    let forward = pixel(&a.rgba8, x, y);
                    let backward = pixel(&b.rgba8, x, y);
                    assert_eq!(forward, backward, "{size:?} at {ratio}× ({x}, {y})");
                    assert_eq!(forward[0], 255, "unexpected stroke at ({x}, {y})");
                    assert_eq!(forward[1], forward[2]);
                    assert_eq!(forward[3], 255);
                }
            }
            for row in 0..5 {
                for col in 0..5 {
                    assert_eq!(
                        pixel(&a.rgba8, (64 * col + 32) * ratio, (56 * row + 28) * ratio),
                        [255, 0, 0, 255]
                    );
                    assert_eq!(
                        pixel(&a.rgba8, 64 * col * ratio, 56 * row * ratio),
                        [255; 4]
                    );
                }
            }
        }
    }
}

#[test]
fn interpolated_linear_border_renders_exact_mirrored_segments_without_extra_ink() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(err) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("no wgpu adapter: {err}");
            return;
        }
        Err(err) => panic!("required wgpu adapter: {err}"),
    };
    let color = Color::rgba(28, 230, 71, 255);
    let a = ShapeDecoration::new(LinearBorder {
        side: BorderSide::solid(color, 2.),
        start: Some(LinearBorderEdge::new(0.5, -1.)),
        top: Some(LinearBorderEdge::new(0.5, -1.)),
        ..LinearBorder::NONE
    });
    let b = ShapeDecoration::new(LinearBorder {
        side: BorderSide::solid(color, 6.),
        start: Some(LinearBorderEdge::new(0.5, 1.)),
        bottom: Some(LinearBorderEdge::new(0.5, 1.)),
        ..LinearBorder::NONE
    });
    for (from, to) in [(&a, &b), (&b, &a)] {
        let decoration = ShapeDecoration::lerp_optional(Some(from), Some(to), 0.5)
            .unwrap()
            .into_owned();
        let build = |direction| {
            RepaintBoundary::new(Directionality::new(
                direction,
                DecoratedShapeBox::new(decoration.clone(), SizedBox::expand()),
            ))
            .into()
        };
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(build(TextDirection::Ltr)).unwrap();
        for direction in [TextDirection::Ltr, TextDirection::Rtl, TextDirection::Ltr] {
            tree.update(boundary, build(direction)).unwrap();
            tree.layout(Constraints::tight(Size::new(80., 60.)))
                .unwrap();
            tree.update_compositor(Instant::now()).unwrap();
            tree.try_paint().unwrap();
            let scene = tree
                .record_repaint_boundary_for_image(boundary, 1.)
                .unwrap();
            let pixels = renderer.capture_layer_image(&scene).unwrap();
            assert_eq!((pixels.width, pixels.height), (80, 60));
            for y in 0..60 {
                for x in 0..80 {
                    let logical_x = if direction == TextDirection::Ltr {
                        x
                    } else {
                        79 - x
                    };
                    let has_ink = (logical_x < 4 && (13..39).contains(&y))
                        || (logical_x < 20 && y < 4)
                        || (logical_x >= 60 && y >= 56);
                    let expected = if has_ink { [28, 230, 71, 255] } else { [0; 4] };
                    let index = 4 * (y * 80 + x);
                    assert_eq!(
                        &pixels.rgba8[index..index + 4],
                        &expected,
                        "{direction:?} ({x},{y})"
                    );
                }
            }
        }
    }
}
