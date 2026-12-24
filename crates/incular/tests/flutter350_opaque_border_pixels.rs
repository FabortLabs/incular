#![cfg(all(feature = "vulkan", any(target_os = "linux", target_os = "windows")))]

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Border, BorderRadius, BorderSide, BoxDecoration, Center, CircleBorder, ColoredBox,
    DecoratedBox, DecoratedShapeBox, RepaintBoundary, ShapeDecoration, SizedBox, Widget,
    internal::WidgetTree,
};

const BACKGROUND: Color = Color::from_argb32(0xffffab40);

fn widget(circle: bool, color: Color) -> Widget {
    let side = BorderSide::solid(color, 12.);
    let child = SizedBox::square(48.);
    let body: Widget = if circle {
        DecoratedShapeBox::new(
            ShapeDecoration::new(CircleBorder::new(side)).color(Color::BLACK),
            child,
        )
        .into()
    } else {
        DecoratedBox::new(child)
            .decoration(
                BoxDecoration::new()
                    .color(Color::BLACK)
                    .border(Border::all(side))
                    .border_radius(BorderRadius::circular(18.)),
            )
            .into()
    };
    RepaintBoundary::new(ColoredBox::new(BACKGROUND, Center::new(body))).into()
}

#[test]
fn rounded_opaque_borders_do_not_leak_black_underfill_into_the_outer_edge() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for border readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(widget(false, Color::WHITE)).unwrap();
    for circle in [false, true] {
        let colors = [Color::WHITE, Color::rgba(255, 255, 255, 254)];
        let [opaque, nearly] = colors.map(|color| {
            tree.update(boundary, widget(circle, color)).unwrap();
            tree.layout(Constraints::tight(Size::new(80., 80.)))
                .unwrap();
            tree.update_compositor(Instant::now()).unwrap();
            let _ = tree.paint();
            let scene = tree
                .record_repaint_boundary_for_image(boundary, 1.)
                .unwrap();
            let pixels = renderer.capture_layer_image(&scene).unwrap();
            assert_eq!((pixels.width, pixels.height), (80, 80));
            pixels.rgba8
        });
        let pixel = |data: &[u8], x: usize, y: usize| {
            let start = (y * 80 + x) * 4;
            <[u8; 4]>::try_from(&data[start..start + 4]).unwrap()
        };
        assert_eq!(pixel(&opaque, 16, 16), [255, 171, 64, 255]);
        assert_eq!(pixel(&opaque, 40, 17), [255; 4]);
        assert_eq!(pixel(&opaque, 40, 40), [0, 0, 0, 255]);
        assert_eq!(pixel(&nearly, 40, 40), [0, 0, 0, 255]);
        let (x, y) = if circle { (22, 23) } else { (21, 21) };
        let white_edge = pixel(&opaque, x, y);
        let dark_edge = pixel(&nearly, x, y);
        eprintln!("circle={circle} case=({x},{y}) opaque={white_edge:?} near={dark_edge:?}");
        assert_eq!(white_edge[0], 255, "only white and gold contribute");
        assert_eq!(white_edge[3], 255);
        assert_eq!(dark_edge[3], 255);
        assert!(
            u16::from(white_edge[1]) > u16::from(dark_edge[1]) + 10
                && u16::from(white_edge[2]) > u16::from(dark_edge[2]) + 5,
            "the nearly opaque border intentionally leaves the full background fill"
        );
    }
}

fn original_spiral(circle: bool, border: Color) -> Widget {
    use incular_widgets::{Container, Positioned, Stack, TextDirection};

    let side = BorderSide::solid(border, 50.);
    let shapes = (26..=100).rev().map(|i| {
        // The original fixture positions the shapes using Dart doubles.
        let radius = f64::from(i) * 2.5;
        let angle = f64::from(i) * 0.5;
        let (sin, cos) = angle.sin_cos();
        let square = Container::new().width(250.).height(250.);
        let tile = if circle {
            square.decoration(ShapeDecoration::new(CircleBorder::new(side)).color(Color::BLACK))
        } else {
            square.decoration(
                BoxDecoration::new()
                    .border_radius(BorderRadius::circular(75.))
                    .color(Color::BLACK)
                    .border(Border::all(side)),
            )
        };
        Positioned::new(tile)
            .left((275. - radius * cos) as f32)
            .top((275. - radius * sin) as f32)
    });
    let outer = CircleBorder::new(BorderSide {
        stroke_align: 1.,
        ..BorderSide::default()
    });
    let base = Container::new()
        .width(800.)
        .height(800.)
        .decoration(ShapeDecoration::new(outer).color(if circle {
            Color::from_argb32(0xffff5252)
        } else {
            BACKGROUND
        }))
        .child(Stack::new(shapes).text_direction(TextDirection::Ltr));
    RepaintBoundary::new(Center::new(base)).into()
}

/// Exact spiral construction from box_decoration_test.dart:577 and
/// shape_decoration_test.dart:150, read back at the golden fixture's 3× DPR.
#[test]
fn original_opaque_border_spirals_keep_the_intended_opacity_differential() {
    const WIDTH: u32 = 2400;
    const HEIGHT: u32 = 1800;
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for original border readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let pixel = |data: &[u8], x: u32, y: u32| {
        let offset = ((y * WIDTH + x) * 4) as usize;
        <[u8; 4]>::try_from(&data[offset..offset + 4]).unwrap()
    };
    for circle in [false, true] {
        let [opaque, near] = [Color::WHITE, Color::rgba(255, 255, 255, 254)].map(|color| {
            let mut tree = WidgetTree::new();
            tree.mount(original_spiral(circle, color)).unwrap();
            tree.layout(Constraints::tight(Size::new(800., 600.)))
                .unwrap();
            tree.update_compositor(Instant::now()).unwrap();
            let display_list = tree.paint();

            // Preserve the full window layout but read strips to keep the
            // 3× software Vulkan submission inside the GPU readback budget.
            use incular_core::{Offset, Rect, Transform};
            use incular_rendering::LayerTree;
            let mut capture = LayerTree::new();
            let root = capture.create_transform(Transform::IDENTITY);
            let picture = capture.create_picture(
                display_list,
                Rect::from_origin_size(Offset::ZERO, Size::new(800., 600.)),
            );
            capture.set_children(root, vec![picture]);
            capture.set_root(root);
            let mut rgba = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
            for y in (0..600).step_by(50) {
                let area = Rect::from_origin_size(Offset::new(0., y as f32), Size::new(800., 50.));
                let scene = capture
                    .record_offset_layer_for_image(root, area, 3.)
                    .unwrap();
                let strip = renderer.capture_layer_image(&scene).unwrap();
                assert_eq!((strip.width, strip.height), (WIDTH, 150));
                rgba.extend(strip.rgba8);
            }
            assert_eq!(rgba.len(), (WIDTH * HEIGHT * 4) as usize);
            rgba
        });
        if let Some(path) = std::env::var_os("INCULAR_BORDER_SPIRAL_DIR") {
            let dir = std::path::PathBuf::from(path);
            let kind = if circle { "circle" } else { "rounded" };
            std::fs::write(dir.join(format!("{kind}-opaque.rgba")), &opaque).unwrap();
            std::fs::write(dir.join(format!("{kind}-near.rgba")), &near).unwrap();
        }
        let outside = if circle {
            [255, 82, 82, 255]
        } else {
            [255, 171, 64, 255]
        };
        for raster in [&opaque, &near] {
            assert_eq!(pixel(raster, 0, 0), [0; 4]);
            assert_eq!(pixel(raster, 1200, 2), outside);
        }
        for (x, y) in [(810, 360), (1650, 1230), (550, 660), (1720, 1500)] {
            assert_eq!(pixel(&opaque, x, y), [255; 4], "opaque ({x}, {y})");
            assert_eq!(pixel(&near, x, y), [254, 254, 254, 255], "near ({x}, {y})");
        }
        assert_eq!(
            pixel(&opaque, 1200, 900),
            if circle { [255; 4] } else { [0, 0, 0, 255] },
        );
        let seams = opaque
            .as_chunks::<4>()
            .0
            .iter()
            .zip(near.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a[0] == 255 && a[3] == 255 && b[0] <= 215 && b[3] == 255)
            .count();
        eprintln!("circle={circle}, darkened overlap pixels: {seams}");
        assert!(
            seams > 10_000,
            "the 254-alpha control must show overlap lines"
        );
    }
}
