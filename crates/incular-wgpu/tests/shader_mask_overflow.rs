//! A shader mask blends only inside its own (possibly rotated) quad: a child
//! painting past the mask keeps those pixels, and a transparent shader does
//! not count as missing coverage outside the quad.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::f32::consts::FRAC_PI_4;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    BlendMode, Brush, DisplayList, GradientStops, LayerTree, LinearGradient, PaintCommand,
};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

const SIDE: f32 = 200.;
const WHITE: [u8; 4] = [255; 4];
const RED: [u8; 4] = [255, 0, 0, 255];
const CLEAR: [u8; 4] = [0; 4];

/// A 100 px mask centered at (100, 100) and rotated by `angle`, over a
/// white child that paints 20 px past the mask's left edge.
fn capture(renderer: &mut WgpuRenderer, angle: f32, shader: Color) -> [[u8; 4]; 5] {
    let transform = Transform::translation(Offset::new(100., 100.))
        .then(Transform::rotation(angle))
        .then(Transform::translation(Offset::new(-50., -50.)));
    let mut child = DisplayList::new();
    let child_rect = Rect::from_origin_size(Offset::new(-20., 0.), Size::new(120., 100.));
    child.push(PaintCommand::Rect {
        rect: child_rect,
        color: Color::WHITE,
    });
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(SIDE, SIDE));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let placed = tree.create_transform(transform);
    let mask = tree.create_shader_mask(
        Brush::Solid(shader),
        BlendMode::Modulate,
        Size::new(100., 100.),
        Transform::IDENTITY,
    );
    let picture = tree.create_picture(child, child_rect);
    tree.set_children(mask, vec![picture]);
    tree.set_children(placed, vec![mask]);
    tree.set_children(root, vec![placed]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    let sample = |x: u32, y: u32| pixel(&frame, x, y);
    let [beyond, overflow, covered] = [-30., -15., 50.].map(|x| {
        let world = transform.transform_point(Offset::new(x, 50.));
        sample(world.x.floor() as u32, world.y.floor() as u32)
    });
    // Either side of the mask's left edge, along a row the child covers.
    let (outside, inside) = if angle == 0. {
        (sample(49, 100), sample(50, 100))
    } else {
        (sample(64, 64), sample(64, 65))
    };
    [beyond, overflow, covered, outside, inside]
}

fn pixel(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * frame.width + x) * 4) as usize;
    frame.rgba8[offset..offset + 4].try_into().unwrap()
}

#[test]
fn shader_mask_preserves_rotated_overflow_without_alpha_as_coverage() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for shader mask readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let red = Color::rgba(255, 0, 0, 255);
    assert_eq!(
        capture(&mut renderer, 0., red),
        [CLEAR, WHITE, RED, WHITE, RED]
    );
    assert_eq!(
        capture(&mut renderer, FRAC_PI_4, red),
        [CLEAR, WHITE, RED, WHITE, RED]
    );
    assert_eq!(
        capture(&mut renderer, FRAC_PI_4, Color::TRANSPARENT),
        [CLEAR, WHITE, CLEAR, WHITE, CLEAR]
    );
}

/// A 16 px white child masked by a red-to-blue ramp, placed by `transform`.
fn ramp(renderer: &mut WgpuRenderer, transform: Transform) -> CapturedFrame {
    let rect = Rect::from_origin_size(Offset::ZERO, Size::new(16., 16.));
    let mut child = DisplayList::new();
    child.push(PaintCommand::Rect {
        rect,
        color: Color::WHITE,
    });
    let shader = Brush::LinearGradient(LinearGradient::new(
        Offset::ZERO,
        Offset::new(16., 0.),
        GradientStops::even(&[Color::rgba(255, 0, 0, 255), Color::rgba(0, 0, 255, 255)]),
    ));
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(64., 32.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let placed = tree.create_transform(transform);
    let mask = tree.create_shader_mask(shader, BlendMode::Modulate, rect.size, Transform::IDENTITY);
    let picture = tree.create_picture(child, rect);
    tree.set_children(mask, vec![picture]);
    tree.set_children(placed, vec![mask]);
    tree.set_children(root, vec![placed]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

/// The 16 px square at device `(x, 8)`, mirrored when `reflect` is set.
fn square_at(frame: &CapturedFrame, x: u32, reflect: bool) -> Vec<[u8; 4]> {
    (8..24)
        .flat_map(|row| {
            (0..16).map(move |column| {
                let column = if reflect { 15 - column } else { column };
                (x + column, row)
            })
        })
        .map(|(x, y)| pixel(frame, x, y))
        .collect()
}

#[test]
fn a_moved_mask_follows_integer_motion_reflection_and_pixel_phase() {
    let Ok(mut renderer) = pollster::block_on(WgpuRenderer::new_headless()) else {
        assert!(std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none());
        return;
    };
    let at = |x: f32| Transform::translation(Offset::new(x, 8.));
    let original = ramp(&mut renderer, at(8.));
    let original = square_at(&original, 8, false);
    assert_ne!(original.first(), original.last());
    // Whole-pixel motion moves the same pixels.
    let moved = ramp(&mut renderer, at(32.));
    assert_eq!(square_at(&moved, 32, false), original);
    // A quarter-pixel phase resamples the ramp.
    let phased = ramp(&mut renderer, at(32.25));
    assert_ne!(square_at(&phased, 32, false), original);
    // A reflection mirrors the ramp, so it cannot reuse the original.
    let reflected = ramp(
        &mut renderer,
        at(48.).then(Transform::scale_non_uniform(-1., 1.)),
    );
    // Mirrored sampling may round the ramp's last bit the other way.
    let mirrored = square_at(&reflected, 32, true);
    let worst = mirrored
        .iter()
        .flatten()
        .zip(original.iter().flatten())
        .map(|(a, b)| a.abs_diff(*b))
        .max();
    assert!(worst <= Some(1), "reflected ramp differs by {worst:?}");
}
