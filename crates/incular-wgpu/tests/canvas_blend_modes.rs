//! Every blend mode on every shape a [`Canvas`] draws with a [`Paint`]:
//! a pixel the shape covers by `c` becomes `lerp(destination, blend, c)`,
//! and a pixel it does not cover keeps the destination.
#![cfg(not(target_arch = "wasm32"))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    BlendMode, Canvas, DisplayList, FillRule, LayerTree, LineCap, Paint, Path, PointMode, RRect,
    Stroke, blend_premultiplied,
};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::sync::Arc;

const MODES: [BlendMode; 29] = [
    BlendMode::SrcOver,
    BlendMode::Src,
    BlendMode::DstOver,
    BlendMode::SrcIn,
    BlendMode::DstIn,
    BlendMode::SrcOut,
    BlendMode::DstOut,
    BlendMode::SrcAtop,
    BlendMode::DstAtop,
    BlendMode::Xor,
    BlendMode::Plus,
    BlendMode::Multiply,
    BlendMode::Screen,
    BlendMode::Overlay,
    BlendMode::Darken,
    BlendMode::Lighten,
    BlendMode::ColorDodge,
    BlendMode::ColorBurn,
    BlendMode::HardLight,
    BlendMode::SoftLight,
    BlendMode::Difference,
    BlendMode::Exclusion,
    BlendMode::Modulate,
    BlendMode::Hue,
    BlendMode::Saturation,
    BlendMode::Color,
    BlendMode::Luminosity,
    BlendMode::Clear,
    BlendMode::Dst,
];

const SOURCE: Color = Color::rgba(200, 80, 120, 192);
const DESTINATIONS: [Color; 3] = [
    Color::rgba(60, 150, 200, 255),
    Color::rgba(48, 96, 144, 128),
    Color::rgba(0, 0, 0, 0),
];
const SIDE: f32 = 32.;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for Canvas blend mode readback: {error}");
            None
        }
        Err(error) => panic!("Required renderer unavailable: {error}"),
    }
}

fn capture_tree(renderer: &mut WgpuRenderer, tree: &mut LayerTree, side: f32) -> CapturedFrame {
    let root = tree.root().expect("test scene root");
    let scene = tree
        .record_offset_layer_for_image(root, rect(0., 0., side, side), 1.)
        .expect("layer image scene");
    renderer
        .capture_layer_image(&scene)
        .expect("captured scene")
}

fn capture(renderer: &mut WgpuRenderer, list: DisplayList, side: f32) -> CapturedFrame {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, rect(0., 0., side, side));
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    capture_tree(renderer, &mut tree, side)
}

/// The premultiplied pixel, on the 0 to 255 scale.
fn pixel(frame: &CapturedFrame, x: u32, y: u32) -> [f32; 4] {
    let at = ((y * frame.width + x) * 4) as usize;
    let [r, g, b, a] = [0, 1, 2, 3].map(|channel| f32::from(frame.rgba8[at + channel]));
    [r * a / 255., g * a / 255., b * a / 255., a]
}

fn premultiplied(color: Color) -> [f32; 4] {
    let [r, g, b, a] =
        [color.red, color.green, color.blue, color.alpha].map(|channel| f32::from(channel) / 255.);
    [r * a, g * a, b * a, a]
}

/// What a pixel covered by `coverage` shows. Skia scales the source of
/// `Plus` by the coverage before the sum is clamped, not the clamped sum.
fn covered(mode: BlendMode, source: Color, destination: [f32; 4], coverage: f32) -> [f32; 4] {
    let source = premultiplied(source);
    if mode == BlendMode::Plus {
        return std::array::from_fn(|i| (source[i] * coverage + destination[i]).min(1.));
    }
    let blended = blend_premultiplied(mode, source, destination);
    std::array::from_fn(|i| destination[i] + (blended[i] - destination[i]) * coverage)
}

#[track_caller]
fn assert_pixel(frame: &CapturedFrame, at: (u32, u32), expected: [f32; 4], what: &str) {
    let actual = pixel(frame, at.0, at.1);
    let expected = expected.map(|channel| channel * 255.);
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(actual, expected)| (actual - expected).abs() <= 2.),
        "{what} at {at:?}: {actual:?}, expected {expected:?}"
    );
}

#[test]
fn every_mode_blends_a_rectangle_in_proportion_to_its_coverage() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    // Coverage comes from the shape's own edge, or from the clip's: Direct3D
    // 11 has no antialiased clip.
    let clips: &[bool] = if cfg!(incular_d3d11) {
        &[false]
    } else {
        &[false, true]
    };
    for mode in MODES {
        for destination in DESTINATIONS {
            for &clipped in clips {
                let mut canvas = Canvas::default();
                canvas.rect(rect(0., 0., SIDE, SIDE), destination);
                let paint = Paint::new().color(SOURCE).blend_mode(mode);
                let shape = rect(8.5, 8., 16., 16.);
                if clipped {
                    canvas.save_clip_rrect(RRect::uniform(shape, 0.));
                    canvas.draw_rect(rect(0., 0., SIDE, SIDE), &paint);
                    canvas.restore();
                } else {
                    canvas.draw_rect(shape, &paint);
                }
                let frame = capture(&mut renderer, canvas.finish(), SIDE);
                let under = premultiplied(destination);
                for (x, coverage) in [(6, 0.), (8, 0.5), (16, 1.), (24, 0.5), (26, 0.)] {
                    assert_pixel(
                        &frame,
                        (x, 16),
                        covered(mode, SOURCE, under, coverage),
                        &format!("{mode:?} over {destination:?}, clipped={clipped}"),
                    );
                }
                assert_pixel(&frame, (16, 5), under, &format!("{mode:?} above the shape"));
            }
        }
    }
}

type Draw = fn(&mut Canvas, &Paint);

fn triangle() -> Arc<Path> {
    let mut path = Path::builder();
    path.move_to(Offset::new(16., 6.))
        .line_to(Offset::new(28., 26.))
        .line_to(Offset::new(4., 26.))
        .close();
    Arc::new(path.build())
}

/// Each covers pixel (16, 16) and leaves pixel (1, 1) alone.
const SHAPES: [(&str, Draw); 11] = [
    ("path", |canvas, paint| {
        canvas.draw_path(triangle(), paint, FillRule::NonZero);
    }),
    ("hard-edged path", |canvas, paint| {
        let paint = paint.clone().anti_alias(false);
        canvas.draw_path(triangle(), &paint, FillRule::NonZero);
    }),
    ("stroked rect", |canvas, paint| {
        let paint = paint.clone().stroke().stroke_width(8.);
        canvas.draw_rect(rect(16.5, 8., 10., 16.), &paint);
    }),
    ("rounded rect", |canvas, paint| {
        canvas.draw_rrect(RRect::uniform(rect(6., 6., 20., 20.), 5.), paint);
    }),
    ("rounded ring", |canvas, paint| {
        canvas.draw_drrect(
            RRect::uniform(rect(4., 4., 24., 24.), 4.),
            RRect::uniform(rect(7., 7., 4., 4.), 1.),
            paint,
        );
    }),
    ("oval", |canvas, paint| {
        canvas.draw_oval(rect(4., 8., 24., 16.), paint);
    }),
    ("circle", |canvas, paint| {
        canvas.draw_circle(Offset::new(16., 16.), 9., paint);
    }),
    ("arc", |canvas, paint| {
        canvas.draw_arc(rect(2., 2., 24., 24.), -1., 3., true, paint);
    }),
    ("line", |canvas, paint| {
        let paint = paint.clone().stroke_width(8.);
        canvas.draw_line(Offset::new(6., 16.5), Offset::new(26., 16.5), &paint);
    }),
    ("points", |canvas, paint| {
        let paint = paint.clone().stroke_settings(Stroke {
            width: 8.,
            cap: LineCap::Round,
            ..Stroke::default()
        });
        let points = [Offset::new(16.5, 16.5), Offset::new(28., 28.)];
        canvas.draw_points(PointMode::Points, &points, &paint);
    }),
    ("polygon", |canvas, paint| {
        let paint = paint.clone().stroke_width(8.);
        let points = [Offset::new(6., 16.5), Offset::new(26., 16.5)];
        canvas.draw_points(PointMode::Polygon, &points, &paint);
    }),
];

#[test]
fn every_shape_uses_the_blend_mode_of_its_paint() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let destination = DESTINATIONS[1];
    let under = premultiplied(destination);
    for (name, draw) in SHAPES {
        for mode in [
            BlendMode::SrcOut,
            BlendMode::Plus,
            BlendMode::Screen,
            BlendMode::Modulate,
            BlendMode::Multiply,
            BlendMode::Overlay,
            BlendMode::Luminosity,
        ] {
            let mut canvas = Canvas::default();
            canvas.rect(rect(0., 0., SIDE, SIDE), destination);
            draw(&mut canvas, &Paint::new().color(SOURCE).blend_mode(mode));
            let frame = capture(&mut renderer, canvas.finish(), SIDE);
            let what = format!("{mode:?} {name}");
            assert_pixel(&frame, (16, 16), covered(mode, SOURCE, under, 1.), &what);
            assert_pixel(&frame, (1, 1), under, &what);
        }
    }
}

/// The layer around such a shape is cut to the shape. Black multiplied onto
/// white is black drawn over white, so nothing of the shape may be missing
/// next to the same shape drawn without a layer: not a hairline that stays a
/// device pixel wide at any scale, nor a miter, nor an antialiased edge.
#[test]
fn the_layer_of_a_blended_shape_holds_all_of_the_shape() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let shapes: [(&str, Draw); 5] = [
        ("hairline", |canvas, paint| {
            let paint = paint.clone().stroke_width(0.);
            canvas.draw_line(Offset::new(2., 3.), Offset::new(9., 5.), &paint);
        }),
        ("thin line", |canvas, paint| {
            let paint = paint.clone().stroke_width(0.25);
            canvas.draw_line(Offset::new(2., 3.), Offset::new(9., 3.), &paint);
        }),
        ("miter", |canvas, paint| {
            let mut path = Path::builder();
            path.move_to(Offset::new(3., 3.))
                .line_to(Offset::new(8., 4.))
                .line_to(Offset::new(3., 6.));
            let paint = paint.clone().stroke().stroke_width(1.);
            canvas.draw_path(Arc::new(path.build()), &paint, FillRule::NonZero);
        }),
        ("circle", |canvas, paint| {
            canvas.draw_circle(Offset::new(5., 5.), 2.3, paint);
        }),
        ("hard edge", |canvas, paint| {
            let paint = paint.clone().anti_alias(false);
            canvas.draw_circle(Offset::new(5., 5.), 2.3, &paint);
        }),
    ];
    let transforms = [
        Transform::IDENTITY,
        Transform::translation(Offset::new(3.3, 2.7)),
        Transform::scale(2.6),
        Transform::translation(Offset::new(10., 4.)).then(Transform::rotation(0.4)),
        Transform::translation(Offset::new(8., 8.)).then(Transform::scale_non_uniform(0.5, 3.)),
    ];
    for (name, draw) in shapes {
        for transform in transforms {
            let mut read = |mode| {
                let mut canvas = Canvas::default();
                canvas.rect(rect(0., 0., SIDE, SIDE), Color::WHITE);
                canvas.save_transform(transform);
                draw(&mut canvas, &Paint::new().blend_mode(mode));
                canvas.restore();
                capture(&mut renderer, canvas.finish(), SIDE).rgba8
            };
            let direct = read(BlendMode::SrcOver);
            let layered = read(BlendMode::Multiply);
            assert!(
                direct.as_chunks::<4>().0.iter().any(|pixel| pixel[0] < 240),
                "{name} under {transform:?} draws something"
            );
            let largest = direct
                .iter()
                .zip(&layered)
                .map(|(direct, layered)| direct.abs_diff(*layered))
                .max();
            assert!(
                largest <= Some(2),
                "{name} under {transform:?} differs by {largest:?}"
            );
        }
    }
}

#[test]
fn a_small_blended_shape_does_not_take_a_window_sized_layer() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let side = 256.;
    let mut canvas = Canvas::default();
    canvas.rect(rect(0., 0., side, side), DESTINATIONS[0]);
    let paint = Paint::new().color(SOURCE).blend_mode(BlendMode::Multiply);
    canvas.draw_circle(Offset::new(100., 100.), 4., &paint);
    canvas.save_transform(
        Transform::translation(Offset::new(60., 60.)).then(Transform::rotation(0.5)),
    );
    canvas.draw_rect(rect(0., 0., 8., 8.), &paint);
    canvas.restore();
    let _ = capture(&mut renderer, canvas.finish(), side);
    let bytes = renderer.counters().offscreen_peak_cached_bytes;
    assert!(
        bytes > 0 && bytes < 2 * 64 * 64 * 4,
        "two shapes under 16 pixels wide took {bytes} bytes"
    );
}

/// Inside a layer a shape blends with what the layer holds, never with what
/// is under it, also when the compositor could draw the group in place.
#[test]
fn a_blended_shape_sees_only_the_group_it_is_drawn_in() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let destination = DESTINATIONS[0];
    let shape = rect(8., 8., 16., 16.);
    for mode in [
        BlendMode::Plus,
        BlendMode::Screen,
        BlendMode::Modulate,
        BlendMode::SrcOut,
        BlendMode::Multiply,
        BlendMode::Hue,
    ] {
        let paint = Paint::new().color(SOURCE).blend_mode(mode);
        let group = blend_premultiplied(mode, premultiplied(SOURCE), [0.; 4]);
        let expected = blend_premultiplied(BlendMode::SrcOver, group, premultiplied(destination));

        let mut canvas = Canvas::default();
        canvas.rect(rect(0., 0., SIDE, SIDE), destination);
        canvas.save_opacity_layer(None, 1.);
        canvas.draw_rect(shape, &paint);
        canvas.restore();
        let frame = capture(&mut renderer, canvas.finish(), SIDE);
        assert_pixel(&frame, (16, 16), expected, &format!("{mode:?} in a layer"));

        let mut under = Canvas::default();
        under.rect(rect(0., 0., SIDE, SIDE), destination);
        let mut over = Canvas::default();
        over.draw_rect(shape, &paint);
        let bounds = rect(0., 0., SIDE, SIDE);
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let under = tree.create_picture(under.finish(), bounds);
        let blend = tree.create_blend(BlendMode::SrcOver);
        let over = tree.create_picture(over.finish(), bounds);
        tree.set_children(blend, vec![over]);
        tree.set_children(root, vec![under, blend]);
        tree.set_root(root);
        let frame = capture_tree(&mut renderer, &mut tree, SIDE);
        assert_pixel(&frame, (16, 16), expected, &format!("{mode:?} in a group"));
    }
}
