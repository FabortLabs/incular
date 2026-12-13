//! Native WGPU pixels for the six pinned Flutter gradient transform goldens.
#![cfg(not(target_arch = "wasm32"))]

use std::{f32::consts::FRAC_PI_4, path::PathBuf, sync::Arc};

use incular_config::{Alignment, Constraints};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{
    Brush, Canvas, CornerRadii, DisplayList, FillRule, GradientStops, Path, RRect,
};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BoxLinearGradient, BoxRadialGradient, BoxSweepGradient, Center, CustomPaint, CustomPainter,
    RepaintBoundary, SizedBox, Widget,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Geometry {
    Square,
    Rounded,
    Path,
}

struct GradientPainter(Brush, Geometry);

impl CustomPainter for GradientPainter {
    fn paint(&self, size: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        let rect = Rect::from_origin_size(Offset::ZERO, size);
        match self.1 {
            Geometry::Square => canvas.rrect(RRect::new(rect, CornerRadii::ZERO), self.0.clone()),
            Geometry::Rounded => {
                canvas.rrect(RRect::new(rect, CornerRadii::uniform(12.)), self.0.clone())
            }
            Geometry::Path => {
                let mut path = Path::builder();
                path.move_to(Offset::ZERO)
                    .line_to(Offset::new(size.width, 0.))
                    .line_to(Offset::new(size.width, size.height))
                    .line_to(Offset::new(0., size.height))
                    .close();
                canvas.fill_path(Arc::new(path.build()), self.0.clone(), FillRule::NonZero);
            }
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.0 != old.0 || self.1 != old.1
    }
}

fn capture(
    renderer: &mut WgpuRenderer,
    size: Size,
    brush: Brush,
    geometry: Geometry,
) -> image::RgbaImage {
    let boundary = Widget::from(RepaintBoundary::new(CustomPaint::from_painter(
        size,
        GradientPainter(brush, geometry),
    )))
    .with_key("captured gradient");
    let root = Center::new(
        SizedBox::new()
            .width(size.width)
            .height(size.height)
            .child(boundary),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let element = runtime
        .tree()
        .element_with_key(&"captured gradient".into())
        .unwrap();
    let command = runtime
        .tree_mut()
        .record_repaint_boundary_for_image(element, 1.)
        .unwrap();
    let capture = renderer.capture_layer_image(&command).unwrap();
    assert_eq!((capture.width, capture.height), (300, 400));
    image::RgbaImage::from_raw(capture.width, capture.height, capture.rgba8).unwrap()
}

fn compare_golden(name: &str, reference: &image::RgbaImage, actual: &image::RgbaImage) {
    assert_eq!(reference.dimensions(), actual.dimensions());
    let mut different = 0;
    let mut max_delta = 0;
    let mut severe = 0;
    for (want, have) in reference.pixels().zip(actual.pixels()) {
        assert_eq!(want[3], have[3], "{name}: alpha coverage drift");
        let delta = want
            .0
            .iter()
            .zip(have.0)
            .map(|(a, b)| a.abs_diff(b))
            .max()
            .unwrap();
        different += u32::from(delta > 0);
        severe += u32::from(delta > 1);
        max_delta = max_delta.max(delta);
    }
    eprintln!("{name}: {different}/120000 RGB pixels differ, max channel delta {max_delta}");
    // Current 8-bit ramp quantization can move colors by one byte. It must
    // never change alpha or turn a seam pixel into the opposite endpoint.
    assert_eq!(
        severe, 0,
        "{name}: {severe} pixels differ by more than one byte"
    );
}

#[test]
fn mounted_gradient_transform_originals_use_the_wgpu_color_and_geometry_pipelines() {
    let Some(output) = std::env::var_os("INCULAR_GRADIENT_CAPTURE_DIR").map(PathBuf::from) else {
        return;
    };
    let mut renderer = pollster::block_on(WgpuRenderer::new_headless()).unwrap();
    let stops = GradientStops::even(&[Color::WHITE, Color::from_argb32(0xff00_0088)]);
    let size = Size::new(300., 400.);
    let rect = Rect::from_origin_size(Offset::ZERO, size);
    for (angle, degrees) in [(FRAC_PI_4, 45), (2. * FRAC_PI_4, 90)] {
        let linear = BoxLinearGradient::new(
            Alignment::CENTER_LEFT,
            Alignment::CENTER_RIGHT,
            stops.clone(),
        )
        .rotated(angle)
        .create_shader(rect, None)
        .unwrap();
        let radial = BoxRadialGradient::new(stops.clone())
            .center(Alignment::TOP_CENTER)
            .rotated(angle)
            .create_shader(rect, None)
            .unwrap();
        let sweep = BoxSweepGradient::new(stops.clone())
            .rotated(angle)
            .create_shader(rect, None)
            .unwrap();
        for (name, brush) in [
            ("linear", Brush::LinearGradient(linear)),
            ("radial", Brush::RadialGradient(radial)),
            ("sweep", Brush::SweepGradient(sweep)),
        ] {
            let actual = capture(&mut renderer, size, brush.clone(), Geometry::Square);
            let filename = format!("{name}_gradient_{degrees}.0.png");
            let reference = image::open(output.join("test").join(&filename))
                .unwrap()
                .to_rgba8();
            actual
                .save(output.join(format!("native-{filename}")))
                .unwrap();
            compare_golden(&filename, &reference, &actual);
            for (x, y) in [(0, 0), (299, 0), (0, 399), (299, 399)] {
                // A one-byte color tolerance must not hide an accidentally
                // clipped corner or an unpainted edge in the mounted view.
                assert_eq!(reference.get_pixel(x, y)[3], 255, "pinned {filename}");
                assert_eq!(actual.get_pixel(x, y)[3], 255, "native {filename}");
            }
            if degrees == 90 && name == "sweep" {
                // At 90 degrees the ray lies between two physical columns.
                // Compare the original and live shader on both sides.
                for image in [&reference, &actual] {
                    assert!(image.get_pixel(149, 300)[0] > 247, "90° start side");
                    assert!(image.get_pixel(150, 300)[0] < 8, "90° end side");
                }
            }
            if degrees == 45 && name == "sweep" {
                for geometry in [Geometry::Square, Geometry::Rounded, Geometry::Path] {
                    let image = if geometry == Geometry::Square {
                        actual.clone()
                    } else {
                        capture(&mut renderer, size, brush.clone(), geometry)
                    };
                    // Pixel centers on x-center == y-center are the start
                    // of the ray. Their two neighbors must stay on different
                    // sides. This uses real vertex/fragment passes, not just
                    // the point-sampling helper.
                    for step in [0, 30, 99] {
                        let (x, y) = (150 + step, 200 + step);
                        assert_eq!(reference.get_pixel(x, y).0, [255; 4], "pinned ({x}, {y})");
                        assert_eq!(image.get_pixel(x, y).0, [255; 4], "{geometry:?} ({x}, {y})");
                        if step > 0 {
                            assert!(image.get_pixel(x + 1, y)[0] < 8, "{geometry:?}: end side");
                            assert!(
                                image.get_pixel(x - 1, y)[0] > 247,
                                "{geometry:?}: start side"
                            );
                        }
                    }
                }
            }
        }
    }
}
