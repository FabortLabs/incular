#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, LayerTree, Paint, PaintStyle, RRect};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

fn read(
    renderer: &mut WgpuRenderer,
    rect: Rect,
    style: PaintStyle,
    rounded: bool,
) -> CapturedFrame {
    let mut canvas = Canvas::default();
    let paint = Paint::new()
        .brush(Color::WHITE)
        .style(style)
        .stroke_width(4.);
    if rounded {
        canvas.draw_rrect(RRect::uniform(rect, 0.), &paint);
    } else {
        canvas.draw_rect(rect, &paint);
    }
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(54., 46.));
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

fn raw_rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        origin: Offset::new(x, y),
        size: Size { width, height },
    }
}

fn alpha(frame: &CapturedFrame, x: u32, y: u32) -> u8 {
    frame.rgba8[((y * frame.width + x) * 4 + 3) as usize]
}
fn count(frame: &CapturedFrame) -> usize {
    frame
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] != 0)
        .count()
}

#[test]
fn canvas_rectangles_match_the_pinned_entire_integer_aligned_geometry() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for rectangle readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    for style in [PaintStyle::Fill, PaintStyle::Stroke] {
        let flat = raw_rect(9., 22., 34., 0.);
        let rect = raw_rect(9., 10., 34., 24.);
        let reference = read(&mut renderer, rect, style, false);
        let reflected = read(&mut renderer, raw_rect(43., 10., -34., 24.), style, false);
        assert_eq!(reflected.rgba8, reference.rgba8);
        let zero_radius = read(&mut renderer, rect, style, true);
        assert_eq!(zero_radius.rgba8, reference.rgba8);
        let flat = read(&mut renderer, flat, style, false);
        let point = read(&mut renderer, raw_rect(26., 22., 0., 0.), style, false);
        assert_eq!(count(&point), 0);
        for y in 0..46 {
            for x in 0..54 {
                let visible = match style {
                    PaintStyle::Fill => (9..43).contains(&x) && (10..34).contains(&y),
                    PaintStyle::Stroke => {
                        (7..45).contains(&x)
                            && (8..36).contains(&y)
                            && !((11..41).contains(&x) && (12..32).contains(&y))
                    }
                };
                assert_eq!(
                    alpha(&reference, x, y),
                    if visible { 255 } else { 0 },
                    "{style:?} normal {x},{y}"
                );
                let flat_visible =
                    style == PaintStyle::Stroke && (9..43).contains(&x) && (20..24).contains(&y);
                assert_eq!(
                    alpha(&flat, x, y),
                    if flat_visible { 255 } else { 0 },
                    "{style:?} flat {x},{y}"
                );
            }
        }
    }
}
