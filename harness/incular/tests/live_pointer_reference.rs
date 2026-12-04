//! The pinned live-binding contact fixture, with actual Runtime dispatch and WGPU.

#![cfg(not(target_arch = "wasm32"))]

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_core::{Color, InputEvent, Offset, PointerPhase, Rect, Size, Transform, time::Instant};
use incular_parity_harness::LivePointerView;
use incular_rendering::{Brush, DisplayList, LayerTree, PaintCommand};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{GestureDetector, Positioned, Stack, Widget};

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

fn sample(rgba: &[u8], x: usize, y: usize) -> &[u8] {
    let start = 4 * (y * 200 + x);
    &rgba[start..start + 4]
}

fn raster(renderer: &mut WgpuRenderer, display: DisplayList) -> Vec<u8> {
    let mut scene = LayerTree::new();
    let root = scene.create_transform(Transform::IDENTITY);
    let picture = scene.create_picture(display, rect(0., 0., 300., 300.));
    scene.set_root(root);
    scene.set_children(root, vec![picture]);
    renderer
        .capture_layer_image(
            &scene
                .record_offset_layer_for_image(root, rect(20., 10., 200., 200.), 1.)
                .unwrap(),
        )
        .unwrap()
        .rgba8
}

fn changed_bounds(frame: &[u8], baseline: &[u8]) -> Option<[usize; 4]> {
    let mut bounds = [200, 200, 0, 0];
    for (pixel, (new, old)) in frame
        .as_chunks::<4>()
        .0
        .iter()
        .zip(baseline.as_chunks::<4>().0)
        .enumerate()
    {
        if new != old {
            let (x, y) = (pixel % 200, pixel / 200);
            bounds[0] = bounds[0].min(x);
            bounds[1] = bounds[1].min(y);
            bounds[2] = bounds[2].max(x + 1);
            bounds[3] = bounds[3].max(y + 1);
        }
    }
    (bounds[2] != 0).then_some(bounds)
}

fn compare_recorded_stages(native: &[Vec<u8>]) {
    let Some(path) = std::env::var_os("INCULAR_LIVE_POINTER_REFERENCE_PNG") else {
        return;
    };
    let expected = image::open(path).unwrap().to_rgba8();
    assert_eq!(expected.dimensions(), (1200, 600));
    let oracle: Vec<_> = [0_u32, 3, 9, 15, 16, 17]
        .into_iter()
        .map(|tile| {
            image::imageops::crop_imm(&expected, 200 * (tile % 6), 200 * (tile / 6), 200, 200)
                .to_image()
                .into_raw()
        })
        .collect();
    assert_eq!(native.len(), oracle.len());
    assert_eq!(
        changed_bounds(&oracle[1], &oracle[0]),
        Some([80, 80, 140, 140])
    );
    assert_eq!(
        changed_bounds(&oracle[2], &oracle[0]),
        Some([80, 40, 190, 190])
    );
    for (stage, (native_frame, reference_frame)) in native.iter().zip(&oracle).enumerate() {
        match (
            changed_bounds(native_frame, &native[0]),
            changed_bounds(reference_frame, &oracle[0]),
        ) {
            (None, None) => {}
            (Some(native), Some(reference)) => {
                assert!(
                    native
                        .iter()
                        .zip(reference)
                        .all(|(a, b)| a.abs_diff(b) <= 1),
                    "stage {stage}: {native:?} vs {reference:?}"
                );
            }
            shapes => panic!("stage {stage}: different indicator visibility {shapes:?}"),
        }
        let raster_differences = native_frame
            .as_chunks::<4>()
            .0
            .iter()
            .zip(reference_frame.as_chunks::<4>().0)
            .zip(
                native[0]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(oracle[0].as_chunks::<4>().0),
            )
            .filter(|((a, b), (old_a, old_b))| (a != old_a || b != old_b) && a != b)
            .count();
        eprintln!("stage {stage}: {raster_differences} differing indicator pixels");
    }
    for frames in [native, &oracle] {
        for (x, y, channel) in [(159, 147, 0), (109, 62, 1)] {
            let channels: Vec<_> = frames[2..]
                .iter()
                .map(|frame| sample(frame, x, y)[channel])
                .collect();
            assert!(
                channels.windows(2).all(|pair| pair[0] > pair[1]),
                "{channels:?}"
            );
        }
    }
}

fn strokes(list: &DisplayList) -> Vec<(Rect, Color, f32)> {
    list.commands()
        .iter()
        .filter_map(|op| match op {
            PaintCommand::StrokePath {
                path,
                brush: Brush::Solid(color),
                stroke,
            } => Some((path.bounds().unwrap(), *color, stroke.width)),
            _ => None,
        })
        .collect()
}

#[test]
fn resized_test_view_routes_taps_and_captures_independent_contacts_and_release_frames() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for live test capture: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let taps = Rc::new(RefCell::new(Vec::new()));
    let target =
        GestureDetector::new(Widget::box_(Size::new(40., 40.), Color::BLACK)).on_tap_down({
            let taps = taps.clone();
            move |details| taps.borrow_mut().push(details.global_position)
        });
    let scene = Stack::new([
        Widget::box_(Size::new(300., 300.), Color::rgba(128, 128, 128, 255)),
        Positioned::from_rect(rect(100., 90., 40., 40.), target).into(),
    ]);
    let mut view = LivePointerView::new(Runtime::new(scene.into()).unwrap(), Size::new(200., 200.));
    view.set_surface_size(Size::new(300., 300.));
    assert!(view.frame_requested());
    let start = Instant::now();
    let baseline = raster(&mut renderer, view.frame_at(start).unwrap());

    let input = |view: &mut LivePointerView, pointer, phase, x, y, ms| {
        let _ = view.input_at(
            InputEvent::PointerWithId {
                pointer,
                phase,
                position: Offset::new(x, y),
            },
            start + Duration::from_millis(ms),
        );
    };
    input(&mut view, 1, PointerPhase::Down, 130., 120., 50);
    let first = view.frame_at(start + Duration::from_millis(150)).unwrap();
    assert_eq!(*taps.borrow(), [Offset::new(130., 120.)]);
    taps.borrow_mut().clear();
    assert_eq!(
        strokes(&first),
        [(
            rect(100., 90., 60., 60.),
            Color::rgba(255, 149, 0, 255),
            1.5
        )]
    );
    let first_pixels = raster(&mut renderer, first);
    assert_ne!(sample(&first_pixels, 109, 101), sample(&baseline, 109, 101));
    assert_eq!(sample(&first_pixels, 141, 110), sample(&baseline, 141, 110));

    input(&mut view, 2, PointerPhase::Down, 130., 80., 150);
    input(&mut view, 1, PointerPhase::Move, 180., 170., 150);
    let moved = view.frame_at(start + Duration::from_millis(250)).unwrap();
    assert_eq!(
        strokes(&moved),
        [
            (
                rect(150., 140., 60., 60.),
                Color::rgba(255, 149, 0, 255),
                1.5
            ),
            (
                rect(100., 50., 60., 60.),
                Color::rgba(212, 255, 0, 255),
                1.5
            ),
        ]
    );
    let moved_pixels = raster(&mut renderer, moved);
    assert_eq!(sample(&moved_pixels, 109, 101), sample(&baseline, 109, 101));
    assert_ne!(sample(&moved_pixels, 159, 147), sample(&baseline, 159, 147));
    assert_ne!(sample(&moved_pixels, 109, 62), sample(&baseline, 109, 62));

    input(&mut view, 1, PointerPhase::Up, 180., 170., 250);
    input(&mut view, 2, PointerPhase::Up, 130., 80., 250);
    let mut red = vec![sample(&moved_pixels, 159, 147)[0]];
    let mut stages = vec![baseline.clone(), first_pixels, moved_pixels];
    for (index, expected) in [(1, 170), (2, 85), (3, 0)] {
        let frame = view
            .frame_at(start + Duration::from_millis(250 + 16 * index))
            .unwrap();
        assert_eq!(
            strokes(&frame)
                .iter()
                .map(|(_, color, _)| color.alpha)
                .collect::<Vec<_>>(),
            if expected == 0 {
                vec![]
            } else {
                vec![expected, expected]
            }
        );
        if expected != 0 {
            assert!(view.frame_requested());
        }
        let rgba = raster(&mut renderer, frame);
        red.push(sample(&rgba, 159, 147)[0]);
        if expected == 0 {
            assert_eq!(rgba, baseline);
        }
        stages.push(rgba);
    }
    compare_recorded_stages(&stages);
    assert!(red.windows(2).all(|pair| pair[0] > pair[1]), "{red:?}");
    assert!(taps.borrow().is_empty());
}
