//! A transform with a filter quality resamples its rasterized child
//! (Flutter `ImageFilter.matrix`). Where that resampling is the identity on
//! device pixels it must reproduce the directly drawn child exactly,
//! including clipped ink, and a rotated source clipped by the target keeps
//! every vertex of its visible octagon.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::f32::consts::FRAC_PI_4;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, DisplayList, FillRule, ImageSampling, LayerId, LayerTree, PaintCommand, Path,
};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for matrix filter readback: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

#[derive(Clone, Copy)]
enum Ink {
    Rect(Rect),
    Oval(Rect),
}

/// Draws `ink` under `transform`, optionally inside a clip, and resampled
/// through a matrix filter when `sampling` is set.
fn capture(
    renderer: &mut WgpuRenderer,
    ink: Ink,
    clip: Option<Rect>,
    transform: Transform,
    sampling: Option<ImageSampling>,
    window: Rect,
    ratio: f64,
) -> CapturedFrame {
    let mut list = DisplayList::new();
    let bounds = match ink {
        Ink::Rect(rect) => {
            list.push(PaintCommand::Rect {
                rect,
                color: Color::WHITE,
            });
            rect
        }
        Ink::Oval(oval) => {
            let mut path = Path::builder();
            path.add_oval(oval);
            list.push(PaintCommand::FillPath {
                path: Arc::new(path.build()),
                brush: Brush::Solid(Color::WHITE),
                fill_rule: FillRule::NonZero,
            });
            oval
        }
    };
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let placed = tree.create_transform(transform);
    tree.update_transform_sampling(placed, sampling);
    let picture = tree.create_picture(list, bounds);
    let child: LayerId = match clip {
        Some(clip) => {
            let layer = tree.create_clip_rect(clip);
            tree.set_children(layer, vec![picture]);
            layer
        }
        None => picture,
    };
    tree.set_children(placed, vec![child]);
    tree.set_children(root, vec![placed]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, window, ratio)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

fn assert_same(filtered: &CapturedFrame, direct: &CapturedFrame, context: &str) {
    assert_eq!(
        (filtered.width, filtered.height),
        (direct.width, direct.height)
    );
    let worst = filtered
        .rgba8
        .iter()
        .zip(&direct.rgba8)
        .map(|(a, b)| a.abs_diff(*b))
        .max();
    assert!(
        worst <= Some(1),
        "{context}: differs by {worst:?}\nfiltered {:?}\ndirect   {:?}",
        filtered.rgba8,
        direct.rgba8
    );
}

const MEDIUM: Option<ImageSampling> = Some(ImageSampling::LinearMipmap);

#[test]
fn source_bounds_resample_exactly_on_the_active_device_grid() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let ink = Ink::Rect(rect(0.5, 1., 4., 6.));
    let window = rect(0., 0., 8., 8.);
    for (transform, ratio) in [
        (Transform::IDENTITY, 1.),
        (Transform::IDENTITY, 2.),
        // Half a logical pixel is a whole device pixel at ratio 2.
        (Transform::translation(Offset::new(0.5, 0.)), 2.),
    ] {
        let filtered = capture(&mut renderer, ink, None, transform, MEDIUM, window, ratio);
        let direct = capture(&mut renderer, ink, None, transform, None, window, ratio);
        assert_same(&filtered, &direct, &format!("{transform:?} at {ratio}"));
    }
}

#[test]
fn clipped_rectangles_and_partly_clipped_ovals_keep_their_exact_ink() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let bounds = rect(0., 0., 8., 6.);
    let window = rect(0., 0., 12., 10.);
    let clip = rect(4., 3., 6., 6.);
    for ink in [Ink::Rect(bounds), Ink::Oval(bounds)] {
        let filtered = capture(
            &mut renderer,
            ink,
            Some(clip),
            Transform::IDENTITY,
            MEDIUM,
            window,
            1.,
        );
        let direct = capture(
            &mut renderer,
            ink,
            Some(clip),
            Transform::IDENTITY,
            None,
            window,
            1.,
        );
        assert_same(&filtered, &direct, "clipped ink");
        assert!(filtered.rgba8.iter().any(|&byte| byte != 0));
    }
    // A clip away from the ink leaves nothing to resample.
    let unrelated = rect(24., 0., 6., 6.);
    let empty = capture(
        &mut renderer,
        Ink::Oval(bounds),
        Some(unrelated),
        Transform::IDENTITY,
        MEDIUM,
        window,
        1.,
    );
    assert!(empty.rgba8.iter().all(|&byte| byte == 0));
}

#[test]
fn a_rotated_source_clipped_by_the_target_keeps_all_eight_vertices() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    // A square rotated a quarter turn into a diamond centered on a 6 px
    // target whose corners reach one pixel past every edge.
    let side = 4. * std::f32::consts::SQRT_2;
    let transform = Transform::translation(Offset::new(3., 3.))
        .then(Transform::rotation(FRAC_PI_4))
        .then(Transform::translation(Offset::new(-side / 2., -side / 2.)));
    let frame = capture(
        &mut renderer,
        Ink::Rect(rect(0., 0., side, side)),
        None,
        transform,
        MEDIUM,
        rect(0., 0., 6., 6.),
        1.,
    );
    let alpha = |x: u32, y: u32| frame.rgba8[((y * 6 + x) * 4 + 3) as usize];
    // The clipped octagon runs (0,2)-(2,0) along each corner: the corner
    // pixels stay nearly empty while every edge keeps its covered span.
    for (x, y) in [(0, 0), (5, 0), (0, 5), (5, 5)] {
        assert!(alpha(x, y) < 48, "corner ({x}, {y}): {}", alpha(x, y));
    }
    for (x, y) in [
        (0, 2),
        (0, 3),
        (5, 2),
        (5, 3),
        (2, 0),
        (3, 0),
        (2, 5),
        (3, 5),
    ] {
        assert!(alpha(x, y) > 200, "edge ({x}, {y}): {}", alpha(x, y));
    }
    assert_eq!(alpha(3, 3), 255);
}
