#![cfg(all(feature = "vulkan", any(target_os = "linux", target_os = "windows")))]

use std::sync::Arc;

use incular_config::Constraints;
use incular_core::{Color, Offset, Size, time::Instant};
use incular_rendering::{Canvas, DisplayList, Path, Stroke};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    CustomPaint, CustomPainter, Placeholder, RepaintBoundary, Widget, internal::WidgetTree,
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct OneDiagonal;

impl CustomPainter for OneDiagonal {
    fn paint(&self, size: Size) -> DisplayList {
        let mut path = Path::builder();
        path.move_to(Offset::ZERO)
            .line_to(Offset::new(size.width, size.height));
        let mut canvas = Canvas::default();
        canvas.stroke_path(
            Arc::new(path.build()),
            Color::from_argb32(0xff455a64),
            Stroke {
                width: 2.,
                ..Stroke::default()
            },
        );
        canvas.finish()
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

#[test]
fn placeholder_stroke_crossings_do_not_change_an_isolated_diagonal_span() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let swatches = [
        Widget::from(CustomPaint::from_painter_filling(OneDiagonal)),
        Widget::from(Placeholder::new()),
    ]
    .map(|widget| {
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(RepaintBoundary::new(widget).into()).unwrap();
        tree.layout(Constraints::tight(Size::new(160., 120.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        (27..34)
            .flat_map(|y| (37..44).map(move |x| (y * 160 + x) * 4 + 3))
            .map(|i| image.rgba8[i])
            .collect::<Vec<_>>()
    });
    for (pixel, (&isolated, &crossed)) in swatches[0].iter().zip(&swatches[1]).enumerate() {
        // The lone line has Flutter's exact coverage. The crossed one, a
        // compound outline, comes close to it.
        assert!(
            isolated.abs_diff(crossed) <= 20,
            "distant contour crossing changed alpha at pixel {pixel}: {isolated} -> {crossed}",
        );
    }
    for (pixel, expected_alpha) in [(9, 159), (31, 165), (17, 214), (40, 245)] {
        let actual = swatches[1][pixel];
        assert!(
            actual.abs_diff(expected_alpha) <= 16,
            "pinned Flutter coverage at pixel {pixel}: {expected_alpha}, native: {actual}",
        );
    }
}

#[test]
fn capture_the_full_unfiltered_placeholder_images() {
    use incular_core::Transform as Affine;
    use incular_widgets::Transform;

    let Some(directory) = std::env::var_os("INCULAR_PLACEHOLDER_RASTER_DIR") else {
        return;
    };
    let directory = std::path::PathBuf::from(directory);
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for (name, stroke, offset) in [
        ("thin", 2., Offset::ZERO),
        ("thick", 4., Offset::ZERO),
        ("offset", 2., Offset::new(50., 50.)),
    ] {
        let root = RepaintBoundary::new(Transform::new(
            Affine::translation(offset),
            Placeholder::new().stroke_width(stroke),
        ));
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(root.into()).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (800, 600));
        std::fs::write(directory.join(format!("incular_{name}.rgba")), image.rgba8).unwrap();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct DiagonalSpec {
    phase: f32,
    reversed: bool,
    outline: bool,
}

impl CustomPainter for DiagonalSpec {
    fn paint(&self, _: Size) -> DisplayList {
        use incular_rendering::FillRule;

        let start = Offset::new(16. + self.phase, 16. + self.phase);
        let end = Offset::new(112. + self.phase, 88. + self.phase);
        let mut path = Path::builder();
        let mut canvas = Canvas::default();
        let color = Color::from_argb32(0xff455a64);
        if self.outline {
            // The 96×72 segment has length 120, so this is its unit normal.
            let normal = Offset::new(-0.6, 0.8);
            path.move_to(start + normal)
                .line_to(end + normal)
                .line_to(end - normal)
                .line_to(start - normal)
                .close();
            canvas.fill_path(Arc::new(path.build()), color, FillRule::NonZero);
        } else {
            let (from, to) = if self.reversed {
                (end, start)
            } else {
                (start, end)
            };
            path.move_to(from).line_to(to);
            canvas.stroke_path(
                Arc::new(path.build()),
                color,
                Stroke {
                    width: 2.,
                    ..Stroke::default()
                },
            );
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}

#[test]
fn capture_isolated_diagonal_stroke_at_four_subpixel_phases() {
    let directory = std::env::var_os("INCULAR_DIAGONAL_STROKE_DIR").map(std::path::PathBuf::from);
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for (phase, prefix) in [(0., "0.0"), (0.25, "0.25"), (0.5, "0.5"), (0.75, "0.75")] {
        for (kind, reversed, outline) in [
            ("stroke", false, false),
            ("reversed", true, false),
            ("outline", false, true),
        ] {
            let mut tree = WidgetTree::new();
            let widget = CustomPaint::from_painter_filling(DiagonalSpec {
                phase,
                reversed,
                outline,
            });
            let boundary = tree.mount(RepaintBoundary::new(widget).into()).unwrap();
            tree.layout(Constraints::tight(Size::new(128., 104.)))
                .unwrap();
            tree.update_compositor(Instant::now()).unwrap();
            let _ = tree.paint();
            let scene = tree
                .record_repaint_boundary_for_image(boundary, 1.)
                .unwrap();
            let image = renderer.capture_layer_image(&scene).unwrap();
            assert_eq!((image.width, image.height), (128, 104));
            assert_eq!(image.rgba8[3], 0);
            assert_eq!(image.rgba8[(52 * 128 + 64) * 4 + 3], 255);
            if outline {
                // Pinned Flutter covers these faint pixels between the caps.
                // The general mesh previously discarded them entirely.
                let (y, alpha) = match prefix {
                    "0.0" => (35, 6),
                    "0.25" => (35, 3),
                    "0.5" => (39, 1),
                    "0.75" => (39, 3),
                    _ => unreachable!(),
                };
                assert_eq!(image.rgba8[(y * 128 + 44) * 4 + 3], alpha, "{prefix}");
            }
            if let Some(directory) = &directory {
                std::fs::write(
                    directory.join(format!("incular_{prefix}_{kind}.rgba")),
                    image.rgba8,
                )
                .unwrap();
            }
        }
    }
}
