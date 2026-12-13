#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    BlendMode, Canvas, ClipCoverage, FillRule, LayerTree, Paint, Path, RSuperellipse,
};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

const COLOR: Color = Color::rgba(33, 118, 226, 255);

fn draw(renderer: &mut WgpuRenderer, mode: usize, typed: bool) -> CapturedFrame {
    let mut canvas = Canvas::default();
    let shape = RSuperellipse::new(
        Rect::from_origin_size(Offset::new(4., 5.), Size::new(40., 28.)),
        [
            Size::new(16., 12.),
            Size::new(3., 6.),
            Size::new(13., 10.),
            Size::ZERO,
        ],
    );
    let generic = || {
        let mut path = Path::builder();
        path.add_rsuperellipse(shape);
        Arc::new(path.build())
    };
    if mode < 2 {
        let paint = Paint::new().color(COLOR);
        let paint = if mode == 1 {
            paint.stroke().stroke_width(2.)
        } else {
            paint
        };
        if typed {
            canvas.draw_rsuperellipse(shape, &paint);
        } else {
            canvas.draw_path(generic(), &paint, FillRule::NonZero);
        }
    } else {
        let coverage = if mode == 2 {
            ClipCoverage::AntiAlias
        } else {
            ClipCoverage::HardEdge
        };
        if typed && mode == 2 {
            canvas.save_clip_rsuperellipse(shape);
        } else if typed {
            canvas.save_clip_rsuperellipse_with_coverage(shape, coverage);
        } else {
            canvas.save_clip_path_with_coverage(generic(), FillRule::NonZero, coverage);
        }
        canvas.save_transform(Transform::translation(Offset::new(999., 999.)));
        canvas.draw_color(COLOR, BlendMode::Src);
        canvas.restore();
        canvas.restore();
    }
    capture(renderer, canvas)
}

fn capture(renderer: &mut WgpuRenderer, canvas: Canvas) -> CapturedFrame {
    capture_at_ratio(renderer, canvas, 1.)
}

fn capture_at_ratio(renderer: &mut WgpuRenderer, canvas: Canvas, ratio: f64) -> CapturedFrame {
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(48., 38.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, ratio)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

#[test]
fn typed_canvas_rsuperellipse_uses_the_same_contour_for_fill_stroke_and_clip() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for rounded superellipse readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    for mode in 0..4 {
        let frame = draw(&mut renderer, mode, true);
        let path = draw(&mut renderer, mode, false);
        assert_eq!((frame.width, frame.height), (48, 38));
        assert_eq!(frame.rgba8, path.rgba8, "typed vs path in mode {mode}");
        let at = |x: usize, y: usize| {
            let i = 4 * (y * frame.width as usize + x);
            &frame.rgba8[i..i + 4]
        };
        assert_eq!(at(1, 1), [0, 0, 0, 0]);
        assert_eq!(at(5, 6), [0, 0, 0, 0]);
        if mode == 1 {
            assert_eq!(at(24, 5), [33, 118, 226, 255]);
            assert_eq!(at(24, 18), [0, 0, 0, 0]);
        } else {
            assert_eq!(at(5, 31), [33, 118, 226, 255]);
            assert_eq!(at(24, 18), [33, 118, 226, 255]);
        }
    }
}

#[test]
fn flat_or_saturated_superellipse_corners_use_the_existing_canvas_primitives() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for rounded superellipse primitive readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = Rect::from_origin_size(Offset::new(4., 5.), Size::new(40., 28.));
    for (oval, radii) in [
        (
            false,
            [
                Size::new(40., 0.),
                Size::ZERO,
                Size::new(0., 28.),
                Size::ZERO,
            ],
        ),
        (true, [Size::new(40., 28.); 4]),
    ] {
        let shape = RSuperellipse::new(rect, radii);
        for mode in 0..4 {
            let draw = |typed| {
                let mut canvas = Canvas::default();
                match mode {
                    0 | 1 => {
                        let paint = Paint::new().color(COLOR);
                        let paint = if mode == 1 {
                            paint.stroke().stroke_width(2.)
                        } else {
                            paint
                        };
                        if typed {
                            canvas.draw_rsuperellipse(shape, &paint);
                        } else if oval {
                            canvas.draw_oval(rect, &paint);
                        } else {
                            canvas.draw_rect(rect, &paint);
                        }
                    }
                    _ => {
                        let soft = mode == 2;
                        let coverage = if soft {
                            ClipCoverage::AntiAlias
                        } else {
                            ClipCoverage::HardEdge
                        };
                        if typed && soft {
                            canvas.save_clip_rsuperellipse(shape);
                        } else if typed {
                            canvas.save_clip_rsuperellipse_with_coverage(shape, coverage);
                        } else if oval {
                            canvas.save_clip_oval_with_coverage(rect, coverage);
                        } else {
                            canvas.save_clip_rect(rect, incular_rendering::ClipOp::Intersect, soft);
                        }
                        canvas.draw_color(COLOR, BlendMode::Src);
                        canvas.restore();
                    }
                }
                canvas
            };
            let typed = capture(&mut renderer, draw(true));
            let primitive = capture(&mut renderer, draw(false));
            let differences = typed
                .rgba8
                .iter()
                .zip(&primitive.rgba8)
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(differences, 0, "oval={oval}, mode={mode}");
        }
    }
}

#[test]
fn a_typed_rsuperellipse_clip_does_not_require_its_own_restore_or_leak() {
    use incular_rendering::ClipOp;

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for grouped superellipse readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    let shape = RSuperellipse::new(
        rect(4., 5., 40., 28.),
        [
            Size::new(16., 12.),
            Size::new(3., 6.),
            Size::new(13., 10.),
            Size::ZERO,
        ],
    );
    let scene = |coverage, rotated| {
        let mut canvas = Canvas::default();
        canvas.save();
        canvas.clip_rect(rect(8., 0., 40., 36.), ClipOp::Intersect, false);
        if rotated {
            canvas.translate(9., 0.);
            canvas.rotate(0.18);
        }
        if let Some(coverage) = coverage {
            canvas.clip_rsuperellipse_with_coverage(shape, coverage);
        } else {
            canvas.clip_rsuperellipse(shape);
        }
        assert_eq!(canvas.save_count(), 2);
        if !rotated {
            assert_eq!(canvas.destination_clip_bounds(), rect(8., 5., 36., 28.));
        }
        canvas.draw_color(COLOR, BlendMode::Src);
        canvas.restore();
        canvas.draw_rect(
            rect(1., 1., 2., 2.),
            &Paint::new().color(Color::rgba(0, 255, 0, 255)),
        );
        canvas
    };

    let default = capture(&mut renderer, scene(None, false));
    let soft = capture(&mut renderer, scene(Some(ClipCoverage::AntiAlias), false));
    let hard = capture(&mut renderer, scene(Some(ClipCoverage::HardEdge), false));
    assert_eq!(default.rgba8, soft.rgba8);
    assert!(
        default
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] != 0 && pixel[3] != 255),
        "{} path commands; soft clip had no fractional coverage",
        shape.to_path().bez_path().elements().len(),
    );
    assert!(
        hard.rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| matches!(pixel[3], 0 | 255))
    );
    for frame in [soft, hard] {
        let at = |x, y| {
            let i = 4 * (y * frame.width as usize + x);
            &frame.rgba8[i..i + 4]
        };
        assert_eq!(at(1, 1), [0, 255, 0, 255]);
        assert_eq!(at(7, 20), [0; 4]);
        assert_eq!(at(8, 20), [33, 118, 226, 255]);
        assert_eq!(at(24, 18), [33, 118, 226, 255]);
    }
    for ratio in [1.5, 2., 3.] {
        for rotated in [false, true] {
            let soft = capture_at_ratio(&mut renderer, scene(None, rotated), ratio);
            let hard = capture_at_ratio(
                &mut renderer,
                scene(Some(ClipCoverage::HardEdge), rotated),
                ratio,
            );
            // The green rectangle after restore is antialiased at fractional
            // display scales independently of the rounded clip above it.
            let first_clip_row = 4 * soft.width as usize * (4. * ratio) as usize;
            let has_fringe = |frame: &CapturedFrame| {
                frame.rgba8[first_clip_row..]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[3] != 0 && pixel[3] != 255)
            };
            assert!(
                has_fringe(&soft),
                "ratio {ratio}, rotated={rotated}: soft rounded clip had no fractional coverage"
            );
            assert!(
                !has_fringe(&hard),
                "ratio {ratio}, rotated={rotated}: hard rounded clip had fractional coverage"
            );
            for frame in [soft, hard] {
                let at = |x: f64, y: f64| {
                    let i =
                        4 * ((y * ratio) as usize * frame.width as usize + (x * ratio) as usize);
                    &frame.rgba8[i..i + 4]
                };
                assert_eq!(at(1.75, 1.75), [0, 255, 0, 255]);
                assert_eq!(at(7., 20.), [0; 4]);
                assert_eq!(at(30., 20.), [33, 118, 226, 255]);
            }
        }
    }
}
