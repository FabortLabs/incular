//! Pinned Flutter 3.50.0 widgets/container_test.dart:635.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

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
            .chunks_exact(4)
            .zip(expected.pixels().chunks_exact(4))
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
                            && a == [255, 235, 60, 128]
                            && b == [0, 0, 0, 0],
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
            diff += 1;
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
