//! Window frames that read their destination (backdrop filters, blend
//! groups) compose into a target sized from the clips and transforms in
//! draw order, and still draw everything outside it.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{
    BlendMode, ClipCoverage, ColorFilter, DisplayList, GaussianBlur, ImageFilter, LayerId,
    PaintCommand,
};
use incular_wgpu::{CapturedFrame, FrameOutcome, WgpuRenderer};

const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255; 4];

fn renderer(width: u32, height: u32) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(PhysicalSize::new(width, height));
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for destination frames: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn frame(renderer: &mut WgpuRenderer, list: &DisplayList) -> CapturedFrame {
    renderer.request_capture();
    assert!(matches!(
        renderer.render(list, 1.).unwrap(),
        FrameOutcome::Presented(_)
    ));
    renderer.take_capture().expect("requested capture").unwrap()
}

fn pixel(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * frame.width + x) * 4) as usize;
    frame.rgba8[offset..offset + 4].try_into().unwrap()
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn fill(rect: Rect, color: Color) -> PaintCommand {
    PaintCommand::Rect { rect, color }
}

/// A backdrop stage that replaces what it reads with `color`.
fn backdrop(enabled: bool, color: Color, bounds: Rect) -> PaintCommand {
    PaintCommand::PushBackdropFilter {
        layer: LayerId::canvas_group(0),
        blur: GaussianBlur::uniform(0.),
        blend_mode: BlendMode::Src,
        enabled,
        stage: None,
        matrix: None,
        image_filter: Some(Arc::new(ImageFilter::color(
            ColorFilter::mode(color, BlendMode::Src).unwrap(),
        ))),
        backdrop_key: None,
        generation: 0,
        bounds,
    }
}

fn list(commands: impl IntoIterator<Item = PaintCommand>) -> DisplayList {
    let mut list = DisplayList::new();
    for command in commands {
        list.push(command);
    }
    list
}

#[test]
fn an_active_backdrop_reads_the_whole_window_only_without_a_finite_clip() {
    let Some(mut renderer) = renderer(40, 32) else {
        return;
    };
    let marker = rect(8., 12., 4., 5.);
    let red = Color::rgba(255, 0, 0, 255);
    for (before, after, enabled, whole_window) in [
        (vec![], vec![], true, true),
        (vec![], vec![], false, false),
        (
            vec![PaintCommand::PushClip { rect: marker }],
            vec![PaintCommand::PopClip],
            true,
            false,
        ),
        // A difference clip still reaches the rest of the window.
        (
            vec![PaintCommand::PushClipRectDifference {
                rect: marker,
                is_anti_alias: false,
            }],
            vec![PaintCommand::PopClip],
            true,
            true,
        ),
        // A clip that ended before the backdrop does not bound it.
        (
            vec![
                PaintCommand::PushClip { rect: marker },
                PaintCommand::PopClip,
            ],
            vec![],
            true,
            true,
        ),
    ] {
        let mut commands = vec![
            fill(rect(0., 0., 40., 32.), Color::rgba(0, 0, 255, 255)),
            PaintCommand::PushOpacity {
                layer: LayerId::canvas_group(1),
                alpha: 0.5,
                generation: 0,
                bounds: marker,
            },
        ];
        commands.extend(before);
        commands.push(backdrop(enabled, red, marker));
        commands.push(PaintCommand::PopEffect);
        commands.extend(after);
        commands.push(PaintCommand::PopOpacity);
        let frame = frame(&mut renderer, &list(commands));
        assert_eq!(
            pixel(&frame, 39, 31) != BLUE,
            whole_window,
            "corner {:?}, enabled {enabled}",
            pixel(&frame, 39, 31)
        );
    }
}

#[test]
fn backdrop_receiving_bounds_intersect_transformed_clips_and_unwind() {
    let Some(mut renderer) = renderer(40, 32) else {
        return;
    };
    let mut commands = vec![
        fill(rect(0., 0., 40., 32.), Color::rgba(0, 0, 255, 255)),
        PaintCommand::PushClip {
            rect: rect(3., 3., 10., 10.),
        },
        PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(5., 6.)),
        },
        // The oval lands at (7, 4)-(17, 11).
        PaintCommand::PushClipOval {
            rect: rect(0., 0., 10., 7.),
            coverage: ClipCoverage::AntiAlias,
            isolation: None,
            clip_transform: Some(Transform::translation(Offset::new(2., -2.))),
        },
        // The hole lands at (8, 7)-(10, 9).
        PaintCommand::PushClipRectDifference {
            rect: rect(3., 1., 2., 2.),
            is_anti_alias: false,
        },
        backdrop(true, Color::WHITE, rect(0., 0., 0., 0.)),
        PaintCommand::PopEffect,
        PaintCommand::PopClip,
        PaintCommand::PopClip,
        PaintCommand::PopTransform,
        PaintCommand::PopClip,
    ];
    let clipped = frame(&mut renderer, &list(commands.clone()));
    assert_eq!(pixel(&clipped, 11, 7), WHITE);
    assert_eq!(pixel(&clipped, 8, 7), BLUE, "inside the difference hole");
    assert_eq!(pixel(&clipped, 4, 4), BLUE, "outside the oval");
    assert_eq!(pixel(&clipped, 20, 20), BLUE);

    // Once every clip has unwound, a second stage reads the whole window.
    commands.push(backdrop(true, Color::WHITE, rect(0., 0., 0., 0.)));
    commands.push(PaintCommand::PopEffect);
    let unwound = frame(&mut renderer, &list(commands));
    assert_eq!(pixel(&unwound, 20, 20), WHITE);
    assert_eq!(pixel(&unwound, 39, 31), WHITE);
}

#[test]
fn destination_composition_follows_nested_affines_in_draw_order() {
    let Some(mut renderer) = renderer(40, 32) else {
        return;
    };
    let frame = frame(
        &mut renderer,
        &list([
            PaintCommand::PushTransform {
                transform: Transform::translation(Offset::new(30., 20.)),
            },
            PaintCommand::PushTransform {
                transform: Transform::from_coefficients([0., 2., -3., 0., 0., 0.]),
            },
            // (1..5, 2..7) maps to (9..24, 22..30).
            PaintCommand::HardEdgeRect {
                rect: rect(1., 2., 4., 5.),
                color: Color::WHITE,
            },
            PaintCommand::PopTransform,
            PaintCommand::PopTransform,
            PaintCommand::HardEdgeRect {
                rect: rect(35., 2., 2., 2.),
                color: Color::WHITE,
            },
            // A destination-reading group elsewhere in the window.
            PaintCommand::PushBlend {
                layer: LayerId::canvas_group(0),
                mode: BlendMode::Multiply,
                generation: 0,
                bounds: rect(0., 0., 4., 4.),
            },
            fill(rect(0., 0., 4., 4.), Color::WHITE),
            PaintCommand::PopEffect,
        ]),
    );
    assert_eq!(pixel(&frame, 9, 22), WHITE);
    assert_eq!(pixel(&frame, 23, 29), WHITE);
    assert_eq!(pixel(&frame, 35, 2), WHITE);
    assert_eq!(pixel(&frame, 36, 3), WHITE);
    assert_eq!(pixel(&frame, 8, 22), [0; 4]);
    assert_eq!(pixel(&frame, 30, 10), [0; 4]);
}

#[test]
fn a_destination_read_inside_nested_clips_stays_inside_them() {
    let Some(mut renderer) = renderer(40, 32) else {
        return;
    };
    let red = Color::rgba(255, 0, 0, 255);
    let frame = frame(
        &mut renderer,
        &list([
            fill(rect(0., 0., 40., 32.), red),
            // A sibling clip before the reading group.
            PaintCommand::PushClip {
                rect: rect(30., 20., 10., 10.),
            },
            fill(rect(0., 0., 40., 32.), Color::rgba(0, 255, 0, 255)),
            PaintCommand::PopClip,
            PaintCommand::PushClip {
                rect: rect(0., 0., 20., 20.),
            },
            PaintCommand::PushClip {
                rect: rect(5., 5., 10., 10.),
            },
            PaintCommand::PushBlend {
                layer: LayerId::canvas_group(0),
                mode: BlendMode::SrcIn,
                generation: 0,
                bounds: rect(0., 0., 40., 32.),
            },
            fill(rect(0., 0., 40., 32.), Color::rgba(0, 0, 255, 255)),
            PaintCommand::PopEffect,
            PaintCommand::PopClip,
            PaintCommand::PopClip,
            // A sibling clip after it.
            PaintCommand::PushClip {
                rect: rect(20., 0., 10., 10.),
            },
            fill(rect(0., 0., 40., 32.), Color::WHITE),
            PaintCommand::PopClip,
        ]),
    );
    assert_eq!(pixel(&frame, 7, 7), BLUE);
    assert_eq!(pixel(&frame, 2, 2), [255, 0, 0, 255]);
    assert_eq!(pixel(&frame, 17, 7), [255, 0, 0, 255]);
    assert_eq!(pixel(&frame, 25, 5), WHITE);
    assert_eq!(pixel(&frame, 35, 25), [0, 255, 0, 255]);
    assert_eq!(pixel(&frame, 35, 5), [255, 0, 0, 255]);
}
