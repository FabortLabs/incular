//! Pinned Flutter 3.50.0 widgets/container_test.dart:635.
#![cfg(all(any(target_os = "linux", target_os = "windows"), feature = "vulkan"))]

use incular_config::{Clip, Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_image::ImageHandle;
use incular_rendering::{Canvas, CornerRadii, Path};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BoxDecoration, Container, Decoration, Directionality, FlutterLogoDecoration, RepaintBoundary,
    ShapeBorder, ShapeDecoration, StadiumBorder, Widget, internal::WidgetTree,
};

const SIZE: Size = Size {
    width: 100.,
    height: 100.,
};
const YELLOW: Color = Color::rgba(255, 235, 59, 128);

struct BottomStrip;

impl ShapeBorder for BottomStrip {
    fn outer_path(&self, rect: Rect) -> Path {
        let strip = Rect::from_origin_size(
            rect.origin + Offset::new(0., rect.size.height - 2.),
            Size::new(rect.size.width, 2.),
        );
        let mut path = Path::builder();
        path.rounded_rect(strip, CornerRadii::ZERO);
        path.build()
    }

    fn inner_path(&self, rect: Rect) -> Path {
        self.outer_path(rect)
    }

    fn paint(&self, _: &mut Canvas, _: Rect) {}
}

fn capture(renderer: &mut WgpuRenderer, decoration: Decoration, clip: Clip) -> (u32, u32, Vec<u8>) {
    let container = Container::builder()
        .clip_behavior(clip)
        .decoration(decoration)
        .child(Widget::box_(SIZE, YELLOW))
        .width(SIZE.width)
        .height(SIZE.height)
        .build();
    let scene = Directionality::new(TextDirection::Rtl, container);
    let mut tree = WidgetTree::new();
    let root = tree.mount(RepaintBoundary::new(scene).into()).unwrap();
    tree.layout(Constraints::tight(SIZE)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let recording = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
    let image = renderer.capture_layer_image(&recording).unwrap();
    (image.width, image.height, image.rgba8)
}

fn fixtures() -> [(&'static str, Decoration, &'static [u8]); 4] {
    macro_rules! golden {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/container_test.getClipPath.",
                $name,
                ".png"
            )).as_slice()
        };
    }
    [
        ("box", BoxDecoration::new().into(), golden!("BoxDecoration")),
        (
            "strip",
            ShapeDecoration::new(BottomStrip).color(Color::WHITE).into(),
            golden!("UnderlineTabIndicator"),
        ),
        (
            "stadium",
            ShapeDecoration::new(StadiumBorder::default()).into(),
            golden!("ShapeDecoration"),
        ),
        (
            "logo",
            FlutterLogoDecoration::default().into(),
            golden!("FlutterLogoDecoration"),
        ),
    ]
}

#[test]
fn container_decorations_clip_the_mounted_child_at_the_pinned_pixel_edges() {
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = executor.block_on(WgpuRenderer::new_headless()).unwrap();
    for (name, decoration, png) in fixtures() {
        let (w, h, actual) = capture(&mut renderer, decoration.clone(), Clip::HardEdge);
        let expected = ImageHandle::from_bytes(png).unwrap();
        let expected = expected.decoded();
        assert_eq!((w, h), (100, 100));
        assert_eq!((w, h), (expected.width(), expected.height()));

        let mut diff = 0;
        let mut covered_diff = 0;
        let mut alpha_diff = 0;
        let mut max = [0; 4];
        for (index, (a, b)) in actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.pixels().as_chunks::<4>().0.iter())
            .enumerate()
        {
            if a == b {
                continue;
            }
            let point = (index % 100, index / 100);
            match name {
                "box" | "strip" => panic!("{name} diverged at {point:?}: {a:?} vs {b:?}"),
                "stadium" => {
                    // The four known hard-raster silhouette deltas are
                    // all on the right/bottom and geometrically inside
                    // the radius. No other pixel or color may change.
                    assert!(
                        [(97, 34), (97, 65), (34, 97), (65, 97)].contains(&point)
                            && *a == [255, 235, 60, 128]
                            && *b == [0, 0, 0, 0],
                        "stadium diverged at {point:?}: {a:?} vs {b:?}"
                    );
                }
                "logo" => {
                    assert!(
                        (13..=86).contains(&point.0)
                            && (5..=94).contains(&point.1)
                            && a[3] >= 128
                            && b[3] >= 128,
                        "logo changed the child or its clip at {point:?}: {a:?} vs {b:?}"
                    );
                }
                _ => unreachable!(),
            }
            // Drivers round a blended byte up or down; Flutter's software
            // renderer rounds down.
            diff += usize::from(a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > 2));
            covered_diff += usize::from((a[3] != 0) != (b[3] != 0));
            alpha_diff += usize::from(a[3] != b[3]);
            for channel in 0..4 {
                max[channel] = max[channel].max(a[channel].abs_diff(b[channel]));
            }
        }
        eprintln!(
            "{name}: {diff} different pixels; coverage {covered_diff}; alpha {alpha_diff}; max delta {max:?}"
        );
        if let Some(dir) = std::env::var_os("INCULAR_CONTAINER_CLIP_CAPTURE_DIR") {
            std::fs::write(
                std::path::Path::new(&dir).join(format!("{name}.rgba")),
                &actual,
            )
            .unwrap();
        }
        if name == "logo" {
            assert!(diff <= 561 && covered_diff == 0 && alpha_diff <= 501);
            assert!(
                max.iter()
                    .zip([38, 12, 41, 40])
                    .all(|(&actual, limit)| actual <= limit)
            );
            let (plain_w, plain_h, unclipped) = capture(&mut renderer, decoration, Clip::None);
            assert_eq!((plain_w, plain_h), (w, h));
            assert!(
                actual == unclipped,
                "a rectangular clip must not alter the logo or its child"
            );
        }
    }
}

#[test]
fn changing_a_container_clip_corner_does_not_remount_or_leave_a_stale_clip() {
    use incular_widgets::{BorderRadiusDirectional, Radius};

    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = executor.block_on(WgpuRenderer::new_headless()).unwrap();
    let scene = |logical, direction| {
        let decoration = if logical {
            BoxDecoration::new().directional_border_radius(BorderRadiusDirectional {
                top_start: Radius::elliptical(16., 8.),
                ..BorderRadiusDirectional::ZERO
            })
        } else {
            BoxDecoration::new()
        };
        Widget::from(RepaintBoundary::new(Directionality::new(
            direction,
            Container::new()
                .decoration(decoration)
                .clip_behavior(Clip::HardEdge)
                .child(Widget::box_(SIZE, Color::WHITE).with_key("painted child")),
        )))
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false, TextDirection::Ltr)).unwrap();
    let mut mounted = None;
    for (logical, direction) in [
        (false, TextDirection::Ltr),
        (true, TextDirection::Ltr),
        (true, TextDirection::Rtl),
        (false, TextDirection::Rtl),
        (true, TextDirection::Rtl),
    ] {
        tree.update(root, scene(logical, direction)).unwrap();
        tree.layout(Constraints::tight(SIZE)).unwrap();
        let child = tree.element_with_key(&"painted child".into()).unwrap();
        let render = tree.render_id(child).unwrap();
        assert_eq!(*mounted.get_or_insert((child, render)), (child, render));
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let actual = renderer
            .capture_layer_image(&tree.record_repaint_boundary_for_image(root, 1.).unwrap())
            .unwrap();
        assert_eq!((actual.width, actual.height), (100, 100));

        let rtl = direction == TextDirection::Rtl;
        for ((x, y), covered) in [(1, 1), (98, 1), (1, 25), (98, 25)].into_iter().zip([
            !logical || rtl,
            !logical || !rtl,
            true,
            true,
        ]) {
            let offset = (y * 100 + x) * 4;
            assert_eq!(
                actual.rgba8[offset..offset + 4],
                if covered { [255; 4] } else { [0; 4] },
                "logical {logical}, {direction:?}, pixel {x},{y}"
            );
        }
    }
}

#[test]
fn live_box_and_shape_decoration_changes_never_clip_the_child_by_default() {
    check_live_box_and_shape_decoration_changes(Clip::None);
}

#[test]
fn live_box_and_shape_decoration_changes_keep_the_requested_clip() {
    check_live_box_and_shape_decoration_changes(Clip::HardEdge);
}

fn check_live_box_and_shape_decoration_changes(clip: Clip) {
    use incular_config::Alignment;
    use incular_widgets::Align;

    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = executor.block_on(WgpuRenderer::new_headless()).unwrap();
    let blue = Color::rgba(0, 0, 255, 255);
    let scene = |use_shape| {
        let decoration: Decoration = if use_shape {
            ShapeDecoration::new(StadiumBorder::default())
                .color(blue)
                .into()
        } else {
            BoxDecoration::new().color(blue).into()
        };
        let child = Widget::from(Align::new(
            Alignment::TOP_LEFT,
            Widget::box_(Size::new(4., 4.), Color::WHITE).with_key("visible corner"),
        ));
        Widget::from(RepaintBoundary::new(
            Container::new()
                .decoration(decoration)
                .clip_behavior(clip)
                .child(child),
        ))
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    let mut mounted = None;
    for use_shape in [false, true, false, true] {
        tree.update(root, scene(use_shape)).unwrap();
        tree.layout(Constraints::tight(SIZE)).unwrap();
        let child = tree.element_with_key(&"visible corner".into()).unwrap();
        let render = tree.render_id(child).unwrap();
        assert_eq!(*mounted.get_or_insert((child, render)), (child, render));
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let actual = renderer
            .capture_layer_image(&tree.record_repaint_boundary_for_image(root, 1.).unwrap())
            .unwrap();
        assert_eq!((actual.width, actual.height), (100, 100));

        for ((x, y), expected) in [
            (
                (1, 1),
                if use_shape && clip != Clip::None {
                    [0; 4]
                } else {
                    [255; 4]
                },
            ),
            ((7, 1), if use_shape { [0; 4] } else { [0, 0, 255, 255] }),
            ((50, 50), [0, 0, 255, 255]),
        ] {
            let offset = (y * 100 + x) * 4;
            assert_eq!(
                actual.rgba8[offset..offset + 4],
                expected,
                "shape={use_shape}, clip={clip:?}, pixel {x},{y}"
            );
        }
    }
}
