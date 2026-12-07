//! Subpixel borders keep Flutter's pinned canvas alpha ramps on both the
//! rounded and the square border pipelines.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Border, DisplayList, LayerTree, PaintCommand, RRect};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

const SIDE: f32 = 64.;

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for border readback: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn border(renderer: &mut WgpuRenderer, radius: f32, width: f32) -> CapturedFrame {
    let rect = Rect::from_origin_size(Offset::new(16.25, 16.25), Size::new(32., 32.));
    let mut list = DisplayList::new();
    list.push(PaintCommand::Border {
        rrect: RRect::uniform(rect, radius),
        border: Border::new(width, Color::BLACK),
    });
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(SIDE, SIDE));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

fn alpha(frame: &CapturedFrame, x: u32, y: u32) -> u8 {
    frame.rgba8[((y * frame.width + x) * 4 + 3) as usize]
}

fn max_alpha(frame: &CapturedFrame) -> u8 {
    frame
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[3])
        .max()
        .unwrap()
}

/// The alpha ramp across the left edge at row 32, from the pinned Flutter
/// canvas test. R8 rounding and Flutter's antialias quantization need not
/// choose the same last bit.
fn check_ramps(renderer: &mut WgpuRenderer, radius: f32, cases: &[(f32, [u8; 6])]) {
    for &(width, expected) in cases {
        let frame = border(renderer, radius, width);
        let actual = [15, 16, 17, 18, 19, 32].map(|x| alpha(&frame, x, 32));
        for (got, reference) in actual.into_iter().zip(expected) {
            assert!(
                got.abs_diff(reference) <= 1,
                "radius {radius}, width {width}: native={actual:?}, reference={expected:?}"
            );
        }
    }
}

#[test]
fn a_subpixel_rounded_border_does_not_leave_a_stronger_edge_than_flutter() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    check_ramps(
        &mut renderer,
        8.,
        &[
            (2., [0, 192, 255, 64, 0, 0]),
            (0.03125, [2, 5, 0, 0, 0, 0]),
            (0.001, [0, 0, 0, 0, 0, 0]),
            (16., [0, 191, 255, 255, 255, 255]),
        ],
    );
    let thin = border(&mut renderer, 8., 0.03125);
    assert!(max_alpha(&thin) <= 12);
    // Stay close to Flutter on the curve too. The shader estimates the
    // normal from a pixel quad; Skia's curve AA uses a different sampling
    // pattern from the straight part of the rim.
    let corners = [(18, 18), (17, 18), (19, 18), (18, 17), (18, 19), (19, 19)]
        .map(|(x, y)| alpha(&thin, x, y));
    for (got, want) in corners.into_iter().zip([4, 0, 3, 0, 3, 0]) {
        assert!(got.abs_diff(want) <= 3, "thin corner alpha: {corners:?}");
    }
    assert!(max_alpha(&border(&mut renderer, 8., 0.001)) <= 1);
}

#[test]
fn the_subpixel_square_border_keeps_its_own_straight_edge_coverage() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    check_ramps(
        &mut renderer,
        0.,
        &[(2., [0, 192, 255, 64, 0, 0]), (0.03125, [0, 8, 0, 0, 0, 0])],
    );
}
