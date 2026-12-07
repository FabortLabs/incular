//! Path meshes depend on a path's device placement only through its linear
//! scaling: translation never changes a mesh, device-equivalent placements
//! render the same pixels, and thin diagonal covers stay conservative.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Brush, DisplayList, FillRule, LayerTree, PaintCommand, Path, Stroke};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for path placement readback: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

/// Captures `command` under `transform` into a `side`-pixel square at
/// `ratio` device pixels per logical pixel.
fn capture(
    renderer: &mut WgpuRenderer,
    command: PaintCommand,
    transform: Transform,
    ratio: f32,
    side: u32,
) -> CapturedFrame {
    let logical = side as f32 / ratio;
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(logical, logical));
    let mut list = DisplayList::new();
    list.push(command);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let placed = tree.create_transform(transform);
    let picture = tree.create_picture(
        list,
        Rect::from_origin_size(Offset::new(-1000., -1000.), Size::new(2000., 2000.)),
    );
    tree.set_children(placed, vec![picture]);
    tree.set_children(root, vec![placed]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, f64::from(ratio))
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

fn stroke(path: Path, width: f32) -> PaintCommand {
    PaintCommand::StrokePath {
        path: Arc::new(path),
        brush: Brush::Solid(Color::WHITE),
        stroke: Stroke {
            width,
            ..Stroke::default()
        },
    }
}

fn alpha(frame: &CapturedFrame, x: u32, y: u32) -> u8 {
    frame.rgba8[((y * frame.width + x) * 4 + 3) as usize]
}

fn ink(frame: &CapturedFrame) -> u64 {
    frame
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| u64::from(pixel[3]))
        .sum()
}

/// The `side`-pixel window of `frame` starting at device `(x, y)`.
fn window(frame: &CapturedFrame, x: u32, y: u32, side: u32) -> Vec<u8> {
    (y..y + side)
        .flat_map(|row| (x..x + side).map(move |column| alpha(frame, column, row)))
        .collect()
}

#[test]
fn a_compound_stroke_renders_the_same_under_device_equivalent_placements() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    // Two crossing contours: their union has concave corners.
    let crossing = || {
        let mut path = Path::builder();
        path.move_to(Offset::new(4., 4.))
            .line_to(Offset::new(24., 10.));
        path.move_to(Offset::new(4., 10.))
            .line_to(Offset::new(24., 4.));
        stroke(path.build(), 2.)
    };
    let base = capture(&mut renderer, crossing(), Transform::IDENTITY, 2., 64);
    let shrunk = capture(&mut renderer, crossing(), Transform::scale(0.5), 4., 64);
    assert_eq!(base.rgba8, shrunk.rgba8);
    let doubled = capture(&mut renderer, crossing(), Transform::scale(2.), 1., 64);
    assert_eq!(base.rgba8, doubled.rgba8);
    assert!(ink(&base) > 0);
}

#[test]
fn a_thin_diagonal_stroke_keeps_its_whole_conservative_cover() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut path = Path::builder();
    path.move_to(Offset::new(16., 16.))
        .line_to(Offset::new(112., 88.));
    let frame = capture(
        &mut renderer,
        stroke(path.build(), 2.),
        Transform::IDENTITY,
        1.,
        128,
    );
    // Every pixel the centerline crosses is covered, end to end.
    for step in 1..48 {
        let t = step as f32 / 48.;
        let (x, y) = (16. + 96. * t, 16. + 72. * t);
        assert!(alpha(&frame, x as u32, y as u32) > 0, "gap at ({x}, {y})");
    }
    // Nothing is painted beyond the stroke's own reach.
    assert_eq!(alpha(&frame, 16, 88), 0);
    assert_eq!(alpha(&frame, 112, 16), 0);
}

#[test]
fn curved_fills_do_not_depend_on_translation_at_any_detail() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    // A curved lens, not an oval, so it tessellates as a general fill.
    let lens = || {
        let mut path = Path::builder();
        path.move_to(Offset::new(2., 8.))
            .quadratic_to(Offset::new(8., -3.), Offset::new(14., 8.))
            .quadratic_to(Offset::new(8., 19.), Offset::new(2., 8.))
            .close();
        PaintCommand::FillPath {
            path: Arc::new(path.build()),
            brush: Brush::Solid(Color::WHITE),
            fill_rule: FillRule::NonZero,
        }
    };
    for ratio in [1., 2., 3., 4.] {
        let side = (16. * ratio) as u32;
        let original = capture(&mut renderer, lens(), Transform::IDENTITY, ratio, side * 2);
        let moved = capture(
            &mut renderer,
            lens(),
            Transform::translation(Offset::new(16., 16.)),
            ratio,
            side * 2,
        );
        assert!(ink(&original) > 0);
        assert_eq!(
            window(&original, 0, 0, side),
            window(&moved, side, side, side),
            "ratio {ratio}"
        );
    }
}

#[test]
fn hairlines_ignore_translation_and_skip_invisible_widths() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let line = |width| {
        let mut path = Path::builder();
        path.move_to(Offset::new(2., 4.25))
            .line_to(Offset::new(14., 9.5));
        stroke(path.build(), width)
    };
    for ratio in [1., 2.] {
        let side = (16. * ratio) as u32;
        let original = capture(
            &mut renderer,
            line(0.),
            Transform::IDENTITY,
            ratio,
            side * 2,
        );
        assert!(ink(&original) > 0);
        let moved = capture(
            &mut renderer,
            line(0.),
            Transform::translation(Offset::new(16., 16.)),
            ratio,
            side * 2,
        );
        assert_eq!(
            window(&original, 0, 0, side),
            window(&moved, side, side, side)
        );
        let negative_zero = capture(
            &mut renderer,
            line(-0.),
            Transform::IDENTITY,
            ratio,
            side * 2,
        );
        assert_eq!(negative_zero.rgba8, original.rgba8);
    }
    let negative = capture(&mut renderer, line(-1.), Transform::IDENTITY, 1., 32);
    assert_eq!(ink(&negative), 0);
    let collapsed = capture(&mut renderer, line(0.), Transform::scale(0.), 1., 32);
    assert_eq!(ink(&collapsed), 0);
}
