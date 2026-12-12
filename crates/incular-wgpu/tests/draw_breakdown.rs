//! A frame's draw calls broken down by what they drew
//! (`RenderStats::draw_breakdown`), as DevTools shows them.
#![cfg(not(target_arch = "wasm32"))]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{
    Brush, ClipCoverage, DisplayList, FillRule, GaussianBlur, LayerTree, PaintCommand, Path, RRect,
};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{FrameOutcome, WgpuRenderer};

#[test]
fn each_draw_is_counted_under_what_it_drew() {
    let mut gpu = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for the draw breakdown: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    gpu.resize(PhysicalSize::new(200, 120));
    let mut text = TextEngine::new();
    let style = TextStyle {
        size: 12.,
        ..TextStyle::default()
    };
    let layout = text.layout("Label", &style, None, TextAlign::Start);
    let run = Arc::clone(&layout.lines[0].runs[0]);
    let mut triangle = Path::builder();
    triangle
        .move_to(Offset::new(150., 10.))
        .line_to(Offset::new(170., 10.))
        .line_to(Offset::new(160., 30.))
        .close();

    let mut list = DisplayList::new();
    // Two separate rectangles share one draw.
    for x in [0., 20.] {
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::new(x, 0.), Size::new(10., 10.)),
            color: Color::rgba(200, 0, 0, 255),
        });
    }
    list.push(PaintCommand::RRect {
        rrect: RRect::uniform(
            Rect::from_origin_size(Offset::new(0., 40.), Size::new(60., 20.)),
            6.,
        ),
        brush: Brush::Solid(Color::rgba(0, 0, 200, 255)),
    });
    list.push(PaintCommand::FillPath {
        path: Arc::new(triangle.build()),
        brush: Brush::Solid(Color::rgba(0, 150, 0, 255)),
        fill_rule: FillRule::NonZero,
    });
    // Text inside a rounded clip: the clip writes and clears a mask.
    list.push(PaintCommand::PushClipRRect {
        rrect: RRect::uniform(
            Rect::from_origin_size(Offset::new(80., 60.), Size::new(100., 40.)),
            12.,
        ),
        coverage: ClipCoverage::default(),
        isolation: None,
    });
    list.push(PaintCommand::PushTransform {
        transform: Transform::translation(Offset::new(84., 70.)),
    });
    list.push(PaintCommand::GlyphRun {
        run,
        color: Color::BLACK,
    });
    list.push(PaintCommand::PopTransform);
    list.push(PaintCommand::PopClip);

    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(200., 120.));
    let mut tree = LayerTree::new();
    let picture = tree.create_picture(list, bounds);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let FrameOutcome::Presented(stats) = gpu.render(&tree.flatten(), 1.).unwrap() else {
        panic!("the frame presents");
    };
    let draws = stats.draw_breakdown;
    assert_eq!(draws.rectangles, 1, "{draws:?}");
    assert_eq!(draws.rounded_rects, 1, "{draws:?}");
    assert_eq!(draws.paths, 1, "{draws:?}");
    assert_eq!(draws.text, 1, "{draws:?}");
    assert!(draws.clip_masks >= 1, "{draws:?}");
    assert_eq!(draws.images, 0, "{draws:?}");
    assert_eq!(draws.layers, 0, "{draws:?}");
    assert_eq!(
        draws.total(),
        u64::from(stats.draw_calls),
        "{draws:?} vs {stats:?}"
    );
    assert_eq!(stats.rectangle_instances, 2);
}

#[test]
fn the_frame_total_includes_offscreen_draws() {
    let mut gpu = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for the draw breakdown: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    gpu.resize(PhysicalSize::new(200, 120));
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::new(40., 30.), Size::new(60., 40.)),
        color: Color::rgba(200, 0, 0, 255),
    });
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(200., 120.));
    let mut tree = LayerTree::new();
    let picture = tree.create_picture(list, bounds);
    // A blur renders its child offscreen, then filters and composites it.
    let blur = tree.create_blur(GaussianBlur::new(4., 4.));
    tree.set_children(blur, vec![picture]);
    tree.set_root(blur);
    let FrameOutcome::Presented(stats) = gpu.render(&tree.flatten(), 1.).unwrap() else {
        panic!("the frame presents");
    };
    let draws = stats.draw_breakdown;
    assert!(draws.rectangles >= 1, "{draws:?}");
    assert!(draws.total() > 1, "{draws:?}");
    assert_eq!(
        u64::from(stats.draw_calls),
        draws.total(),
        "{draws:?} vs {stats:?}"
    );
}

#[test]
fn draws_are_attributed_to_the_picture_that_started_them() {
    let mut gpu = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for the draw breakdown: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    gpu.resize(PhysicalSize::new(200, 120));
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(200., 120.));
    let mut tree = LayerTree::new();
    // Rectangles: one draw however many there are.
    let mut plain = DisplayList::new();
    for x in [0., 20., 40.] {
        plain.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::new(x, 0.), Size::new(10., 10.)),
            color: Color::rgba(200, 0, 0, 255),
        });
    }
    // Rectangles inside a rounded clip: a mask, the fill and the clear.
    let mut clipped = DisplayList::new();
    clipped.push(PaintCommand::PushClipRRect {
        rrect: RRect::uniform(
            Rect::from_origin_size(Offset::new(0., 40.), Size::new(100., 40.)),
            12.,
        ),
        coverage: ClipCoverage::default(),
        isolation: None,
    });
    clipped.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::new(0., 40.), Size::new(100., 40.)),
        color: Color::rgba(0, 0, 200, 255),
    });
    clipped.push(PaintCommand::PopClip);
    let first = tree.create_picture(plain, bounds);
    let second = tree.create_picture(clipped, bounds);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![first, second]);
    tree.set_root(root);

    assert!(gpu.draw_sources().is_empty());
    gpu.render(&tree.flatten(), 1.).unwrap();
    assert!(gpu.draw_sources().is_empty(), "off by default");

    gpu.set_draw_attribution(true);
    // Move a picture so the frame lowers again instead of reusing.
    tree.set_children(root, vec![second, first]);
    let FrameOutcome::Presented(stats) = gpu.render(&tree.flatten(), 1.).unwrap() else {
        panic!("the frame presents");
    };
    let sources = gpu.draw_sources();
    let batches = |layer| {
        sources
            .iter()
            .filter(|source| source.picture == layer)
            .map(|source| source.batches)
            .sum::<u32>()
    };
    assert_eq!(batches(first), 1, "{sources:?}");
    assert!(batches(second) > batches(first), "{sources:?}");
    assert_eq!(sources[0].picture, second, "painter order: {sources:?}");
    let attributed: u32 = sources.iter().map(|source| source.batches).sum();
    assert!(attributed <= stats.draw_calls, "{sources:?} vs {stats:?}");

    gpu.set_draw_attribution(false);
    assert!(gpu.draw_sources().is_empty());
}
