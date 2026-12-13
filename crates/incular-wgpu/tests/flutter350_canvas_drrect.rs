#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, LayerTree, Paint, PaintStyle, RRect};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

fn shape(x: f32, y: f32, w: f32, h: f32, radius: f32) -> RRect {
    RRect::uniform(
        Rect::from_origin_size(Offset::new(x, y), Size::new(w, h)),
        radius,
    )
}

fn capture(
    renderer: &mut WgpuRenderer,
    outer: RRect,
    inner: RRect,
    style: PaintStyle,
    color: Color,
) -> CapturedFrame {
    let mut canvas = Canvas::default();
    canvas.draw_drrect(
        outer,
        inner,
        &Paint::new().brush(color).style(style).stroke_width(3.),
    );
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(68., 56.));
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

#[test]
fn rounded_cutouts_and_strokes_match_pinned_interior_samples() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for rounded cutout readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let outer = shape(8., 8., 48., 40., 10.);
    let fill = PaintStyle::Fill;
    let stroke = PaintStyle::Stroke;
    let cases = [
        (
            "nested fill",
            shape(22., 19., 20., 17., 4.),
            fill,
            &[(10, 28), (44, 28), (50, 28)][..],
            &[(24, 29), (33, 28), (59, 28), (8, 8)][..],
        ),
        (
            "nested stroke",
            shape(22., 19., 20., 17., 4.),
            stroke,
            &[(22, 28), (55, 28), (30, 8)][..],
            &[(10, 28), (24, 29), (33, 28), (44, 28)][..],
        ),
        (
            "touching fill",
            shape(22., 19., 34., 17., 4.),
            fill,
            &[(14, 28), (18, 20)][..],
            &[(33, 28), (50, 28), (55, 28)][..],
        ),
        (
            "touching stroke",
            shape(22., 19., 34., 17., 4.),
            stroke,
            &[(22, 28), (55, 28), (30, 8)][..],
            &[(24, 29), (50, 28), (59, 28)][..],
        ),
        (
            "outside fill",
            shape(32., 19., 32., 17., 4.),
            fill,
            &[][..],
            &[(24, 29), (50, 28), (59, 28)][..],
        ),
        (
            "outside stroke",
            shape(32., 19., 32., 17., 4.),
            stroke,
            &[][..],
            &[(24, 29), (50, 28), (59, 28)][..],
        ),
        (
            "identical fill",
            outer,
            fill,
            &[][..],
            &[(14, 28), (33, 28), (55, 28)][..],
        ),
        (
            "identical stroke",
            outer,
            stroke,
            &[(55, 28), (30, 8)][..],
            &[(14, 28), (33, 28)][..],
        ),
        (
            "corner toggle",
            shape(8., 8., 5., 6., 0.),
            fill,
            &[(9, 9), (16, 10)][..],
            &[(12, 11), (55, 11)][..],
        ),
        (
            "empty inner fill",
            shape(18., 20., 0., 5., 0.),
            fill,
            &[(22, 28), (33, 28), (50, 28)][..],
            &[(8, 8), (59, 28)][..],
        ),
        (
            "empty inner stroke",
            shape(18., 20., 0., 5., 0.),
            stroke,
            &[(55, 28), (30, 8)][..],
            &[(18, 23), (33, 28), (59, 28)][..],
        ),
    ];
    for (name, inner, style, inside, outside) in cases {
        let frame = capture(&mut renderer, outer, inner, style, Color::WHITE);
        let alpha = |x, y| frame.rgba8[((y * frame.width + x) * 4 + 3) as usize];
        for &(x, y) in inside {
            assert!(alpha(x, y) >= 180, "{name} at {x},{y}: {}", alpha(x, y));
        }
        for &(x, y) in outside {
            assert!(alpha(x, y) <= 20, "{name} at {x},{y}: {}", alpha(x, y));
        }
        if inside.is_empty() {
            assert!(
                frame
                    .rgba8
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| pixel[3] == 0),
                "{name}"
            );
        }
    }
    for inner in [
        shape(18., 20., 0., 5., 0.),
        outer,
        shape(22., 19., 34., 17., 4.),
    ] {
        let frame = capture(
            &mut renderer,
            outer,
            inner,
            stroke,
            Color::rgba(255, 255, 255, 96),
        );
        assert_eq!(frame.rgba8[(28 * 68 + 55) * 4 + 3], 96, "{inner:?}");
    }
}
