#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, LayerTree, LineCap, Paint, PointMode, Stroke};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

const POINTS: [Offset; 5] = [
    Offset::new(10., 10.),
    Offset::new(30., 10.),
    Offset::new(30., 30.),
    Offset::new(10., 30.),
    Offset::new(50., 30.),
];

fn read(
    renderer: &mut WgpuRenderer,
    mode: PointMode,
    cap: LineCap,
    width: f32,
    points: &[Offset],
) -> CapturedFrame {
    read_scaled(renderer, mode, cap, width, points, 1.)
}

fn read_scaled(
    renderer: &mut WgpuRenderer,
    mode: PointMode,
    cap: LineCap,
    width: f32,
    points: &[Offset],
    scale: f64,
) -> CapturedFrame {
    let mut canvas = Canvas::default();
    let paint = Paint::new()
        .brush(Color::rgba(255, 255, 255, 96))
        .stroke_settings(Stroke {
            cap,
            width,
            ..Default::default()
        });
    canvas.draw_points(mode, points, &paint);
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(60., 42.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, scale)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

fn alpha(frame: &CapturedFrame, x: u32, y: u32) -> u8 {
    frame.rgba8[((y * frame.width + x) * 4 + 3) as usize]
}

#[test]
fn point_modes_do_not_connect_or_close_the_wrong_segments() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for point mode readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let pairs = read(&mut renderer, PointMode::Lines, LineCap::Butt, 6., &POINTS);
    let polygon = read(
        &mut renderer,
        PointMode::Polygon,
        LineCap::Butt,
        6.,
        &POINTS,
    );
    for (x, y, paired, connected) in [
        (20, 10, 96, 96),
        (30, 20, 0, 96),
        (20, 30, 96, 156),
        (40, 30, 0, 96),
        (50, 30, 0, 0),
        (10, 20, 0, 0),
        (29, 10, 96, 156),
    ] {
        assert_eq!(alpha(&pairs, x, y), paired, "pairs {x},{y}");
        assert_eq!(alpha(&polygon, x, y), connected, "polygon {x},{y}");
    }
    let square = read(
        &mut renderer,
        PointMode::Points,
        LineCap::Square,
        6.,
        &POINTS,
    );
    let butt = read(&mut renderer, PointMode::Points, LineCap::Butt, 6., &POINTS);
    let round = read(
        &mut renderer,
        PointMode::Points,
        LineCap::Round,
        6.,
        &POINTS,
    );
    assert_eq!(square.rgba8, butt.rgba8);
    assert_eq!(alpha(&round, 10, 10), 96);
    assert_eq!(alpha(&square, 7, 7), 96);
    assert!(alpha(&round, 7, 7) < 32);
    assert_eq!(alpha(&round, 20, 10), 0);

    let same = [POINTS[0]; 2];
    let no_cap = read(&mut renderer, PointMode::Lines, LineCap::Butt, 6., &same);
    assert!(no_cap.rgba8.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
    for cap in [LineCap::Square, LineCap::Round] {
        let cap_point = read(&mut renderer, PointMode::Lines, cap, 6., &same);
        assert_eq!(alpha(&cap_point, 10, 10), 96);
    }
    let hairline = read(&mut renderer, PointMode::Points, LineCap::Butt, 0., &POINTS);
    for (x, y, expected) in [
        (9, 9, 24),
        (10, 9, 24),
        (10, 10, 24),
        (10, 8, 0),
        (20, 10, 0),
    ] {
        assert_eq!(alpha(&hairline, x, y), expected, "hairline {x},{y}");
    }

    let doubled = read_scaled(
        &mut renderer,
        PointMode::Points,
        LineCap::Butt,
        0.,
        &POINTS[..1],
        2.,
    );
    assert_eq!((doubled.width, doubled.height), (120, 84));
    for (x, y, expected) in [
        (19, 19, 24),
        (20, 19, 24),
        (19, 20, 24),
        (20, 20, 24),
        (20, 18, 0),
    ] {
        assert_eq!(alpha(&doubled, x, y), expected, "2x hairline {x},{y}");
    }
    let aligned = read(
        &mut renderer,
        PointMode::Points,
        LineCap::Butt,
        0.,
        &[Offset::new(10.5, 10.5)],
    );
    assert_eq!(alpha(&aligned, 10, 10), 96);
    assert_eq!(
        aligned
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] != 0)
            .count(),
        1
    );
    let phase = [Offset::new(10.25, 10.25)];
    let square_phase = read(
        &mut renderer,
        PointMode::Points,
        LineCap::Square,
        0.,
        &phase,
    );
    for cap in [LineCap::Butt, LineCap::Round, LineCap::Square] {
        let actual = read(&mut renderer, PointMode::Points, cap, 0., &phase);
        assert_eq!(actual.rgba8, square_phase.rgba8);
        for mode in [PointMode::Lines, PointMode::Polygon] {
            let degenerate = read(&mut renderer, mode, cap, 0., &[phase[0]; 2]);
            assert!(
                degenerate
                    .rgba8
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[3] == 0)
            );
        }
    }
    for (x, y, expected) in [
        (9, 9, 6),
        (10, 9, 18),
        (9, 10, 18),
        (10, 10, 54),
        (10, 11, 0),
    ] {
        assert_eq!(alpha(&square_phase, x, y), expected);
    }
}
