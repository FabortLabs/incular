#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    BlendMode, Brush, Canvas, ColorFilter, FillRule, GradientStops, LayerTree, LinearGradient,
    Paint, Path,
};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

fn read(
    renderer: &mut WgpuRenderer,
    source: Brush,
    filter: Option<ColorFilter>,
    rectangle: bool,
    mode: BlendMode,
) -> CapturedFrame {
    let mut canvas = Canvas::default();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(32., 32.));
    canvas.rect(bounds, Color::rgba(40, 96, 152, 255));
    let paint = Paint::new()
        .brush(source)
        .blend_mode(mode)
        .color_filter(filter);
    if rectangle {
        canvas.draw_rect(
            Rect::from_origin_size(Offset::new(8., 8.), Size::new(16., 16.)),
            &paint,
        );
    } else {
        let mut path = Path::builder();
        path.move_to(Offset::new(8., 8.))
            .line_to(Offset::new(24., 8.))
            .line_to(Offset::new(8., 24.))
            .close();
        canvas.draw_path(Arc::new(path.build()), &paint, FillRule::NonZero);
    }
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

fn pixel(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let start = ((y * frame.width + x) * 4) as usize;
    frame.rgba8[start..start + 4].try_into().unwrap()
}

#[test]
fn destination_out_uses_filtered_source_alpha_and_never_erases_bounds_corners() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for Canvas DstOut readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let zero = ColorFilter::matrix([
        1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 0., 0.,
    ]);
    let opaque = ColorFilter::matrix([
        1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 0., 1.,
    ]);
    for (color, filter, alpha, edge) in [
        (Color::rgba(255, 0, 0, 255), None, 0_u8, 127_u8),
        (Color::rgba(255, 0, 0, 255), Some(zero), 255, 255),
        (Color::rgba(255, 0, 0, 0), Some(opaque), 0, 127),
        (Color::rgba(255, 0, 0, 96), None, 159, 207),
    ] {
        let triangle = read(
            &mut renderer,
            Brush::Solid(color),
            filter,
            false,
            BlendMode::DstOut,
        );
        assert_eq!(pixel(&triangle, 11, 11)[3], alpha);
        assert_eq!(pixel(&triangle, 22, 22), [40, 96, 152, 255]);
        assert_eq!(pixel(&triangle, 2, 2), [40, 96, 152, 255]);
        let actual = pixel(&triangle, 15, 16);
        assert!(
            actual[3].abs_diff(edge) <= 1,
            "edge {actual:?} expected alpha {edge}"
        );
        if alpha == 255 {
            assert!(
                triangle
                    .rgba8
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == [40, 96, 152, 255])
            );
        }
        let rect = read(
            &mut renderer,
            Brush::Solid(color),
            filter,
            true,
            BlendMode::DstOut,
        );
        assert_eq!(pixel(&rect, 11, 11)[3], alpha);
        assert_eq!(pixel(&rect, 22, 22)[3], alpha);
        assert_eq!(pixel(&rect, 2, 2), [40, 96, 152, 255]);
    }

    let fade = Brush::LinearGradient(LinearGradient::new(
        Offset::new(8., 0.),
        Offset::new(25., 0.),
        GradientStops::even(&[Color::TRANSPARENT, Color::WHITE]),
    ));
    let half_alpha = ColorFilter::matrix([
        1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 0.5, 0.,
    ]);
    let erased = read(
        &mut renderer,
        fade,
        Some(half_alpha),
        true,
        BlendMode::DstOut,
    );
    assert!(pixel(&erased, 16, 11)[3].abs_diff(191) <= 1);
    assert_eq!(pixel(&erased, 2, 2), [40, 96, 152, 255]);

    // These modes also leave unpainted destination pixels alone.
    for (mode, color, filter, coverage, half_covered) in [
        (BlendMode::DstIn, Color::rgba(255, 0, 0, 96), None, 96, 176),
        (BlendMode::DstIn, Color::WHITE, Some(zero), 0, 127),
        (
            BlendMode::DstIn,
            Color::rgba(255, 0, 0, 0),
            Some(opaque),
            255,
            255,
        ),
        (BlendMode::Clear, Color::TRANSPARENT, Some(zero), 0, 127),
        (BlendMode::Dst, Color::WHITE, Some(opaque), 255, 255),
    ] {
        let triangle = read(&mut renderer, Brush::Solid(color), filter, false, mode);
        assert_eq!(pixel(&triangle, 11, 11)[3], coverage, "{mode:?}");
        assert_eq!(pixel(&triangle, 22, 22), [40, 96, 152, 255], "{mode:?}");
        assert!(
            pixel(&triangle, 15, 16)[3].abs_diff(half_covered) <= 1,
            "{mode:?}"
        );
        let rect = read(&mut renderer, Brush::Solid(color), filter, true, mode);
        assert_eq!(pixel(&rect, 22, 22)[3], coverage, "{mode:?}");
        assert_eq!(pixel(&rect, 2, 2), [40, 96, 152, 255], "{mode:?}");
        if coverage == 255 {
            assert!(
                triangle
                    .rgba8
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == [40, 96, 152, 255]),
                "{mode:?}"
            );
            assert!(
                rect.rgba8
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == [40, 96, 152, 255]),
                "{mode:?}"
            );
        }
    }
}
