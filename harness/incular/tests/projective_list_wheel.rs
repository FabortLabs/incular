//! End-to-end mounted wheel projection: pixels, touch and retained source.

#![cfg(not(target_arch = "wasm32"))]

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size};
use incular_rendering::{DisplayList, LayerId, PaintCommand};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    ColoredBox, Directionality, FixedExtentScrollController, GestureDetector, ListWheelScrollView,
    RawPointerEvent, RepaintBoundary, SizedBox, WheelChildDelegate, WheelProjection, Widget,
};

const SAMPLES: [(u8, f32, f32); 7] = [
    (7, 376.6842, 58.28952),
    (8, 388.24918, 114.88297),
    (9, 396.80582, 198.58441),
    (10, 400., 300.),
    (11, 396.80582, 401.4156),
    (12, 388.24918, 485.11703),
    (13, 376.6842, 541.7105),
];

fn row_color(row: u8) -> Color {
    Color::rgba(
        row.wrapping_mul(17),
        row.wrapping_mul(37),
        row.wrapping_mul(61),
        255,
    )
}

fn source_of(list: &DisplayList, row: u8) -> (LayerId, u64, incular_core::Matrix4) {
    let mut stage = None;
    for command in list.expanded().commands() {
        match command {
            PaintCommand::PushProjectiveTransform {
                layer,
                generation,
                matrix,
                ..
            } => {
                stage = Some((*layer, *generation, **matrix));
            }
            PaintCommand::PopEffect => stage = None,
            PaintCommand::Rect { color, .. } if *color == row_color(row) => {
                return stage.expect("wheel picture must be drawn through the retained projection");
            }
            _ => {}
        }
    }
    panic!("row {row} was not painted");
}

#[test]
fn flutter_projected_centers_are_the_same_rows_in_pixels_and_touch() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for mounted wheel readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let fixed = FixedExtentScrollController::with_item_extent(10, 100.);
    let taps = Rc::new(RefCell::new(Vec::new()));
    let rows = (0..100u8)
        .map(|row| {
            let seen = taps.clone();
            GestureDetector::new(ColoredBox::new(row_color(row), SizedBox::square(100.)))
                .on_tap(move || seen.borrow_mut().push(row))
                .into()
        })
        .collect();
    let mut wheel =
        ListWheelScrollView::new(fixed.controller(), 100., WheelChildDelegate::children(rows));
    wheel
        .viewport_mut()
        .set_projection(WheelProjection::new(2., 0.003, 0.15, 1.));
    let scene = RepaintBoundary::new(Directionality::new(TextDirection::Ltr, wheel));
    let mut runtime = Runtime::new(Widget::from(scene)).unwrap();
    let start = Instant::now();
    let constraints = Constraints::tight(Size::new(800., 600.));
    let first = runtime.run_frame_at(constraints, start).unwrap().0;
    let (source, generation, initial_projection) = source_of(&first, 9);

    let root = runtime.tree().root().unwrap();
    let image = renderer
        .capture_layer_image(
            &runtime
                .tree_mut()
                .record_repaint_boundary_for_image(root, 1.)
                .unwrap(),
        )
        .unwrap();
    let pixel = |x: f32, y: f32| {
        let first = (4 * (y as u32 * image.width + x as u32)) as usize;
        <[u8; 4]>::try_from(&image.rgba8[first..first + 4]).unwrap()
    };
    assert_eq!(pixel(10., 58.), [0; 4]);
    for (index, (row, x, y)) in SAMPLES.into_iter().enumerate() {
        let color = row_color(row);
        let expected = [color.red, color.green, color.blue, 255];
        for (actual, expected) in pixel(x, y).into_iter().zip(expected) {
            assert!(actual.abs_diff(expected) <= 1, "row {row} at ({x}, {y})");
        }
        for (tick, phase, buttons) in [
            (1, PointerPhase::Down, PRIMARY_POINTER_BUTTON),
            (2, PointerPhase::Up, 0),
        ] {
            let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                buttons,
                Offset::new(x, y),
                phase,
                start + Duration::from_millis(index as u64 * 10 + tick),
            ));
        }
    }
    assert_eq!(*taps.borrow(), [7, 8, 9, 10, 11, 12, 13]);

    assert!(fixed.jump_to_item(11, 100.));
    let after = runtime
        .run_frame_at(constraints, start + Duration::from_millis(160))
        .unwrap()
        .0;
    let (same_source, same_generation, after_projection) = source_of(&after, 9);
    assert_eq!((same_source, same_generation), (source, generation));
    assert_ne!(after_projection, initial_projection);
}

#[test]
fn partially_overlapping_rows_split_at_the_magnifier_band() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for magnifier readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let controller = incular_scroll::ScrollController::new().with_initial_scroll_offset(106.);
    let taps = Rc::new(RefCell::new(Vec::new()));
    let rows = [
        Color::rgba(255, 0, 0, 255),
        Color::rgba(0, 255, 0, 255),
        Color::rgba(0, 0, 255, 255),
        Color::rgba(255, 255, 0, 255),
        Color::rgba(255, 0, 255, 255),
        Color::rgba(0, 255, 255, 255),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, color)| {
        let taps = taps.clone();
        GestureDetector::new(ColoredBox::new(color, SizedBox::new().width(100.)))
            .on_tap(move || taps.borrow_mut().push(index))
            .into()
    })
    .collect();
    let mut wheel =
        ListWheelScrollView::new(controller.clone(), 60., WheelChildDelegate::children(rows));
    wheel.viewport_mut().set_magnifier(true, 1.5);
    wheel.viewport_mut().set_over_under_center_opacity(0.5);
    let scene = RepaintBoundary::new(Directionality::new(TextDirection::Ltr, wheel));
    let mut runtime = Runtime::new(Widget::from(scene)).unwrap();
    let start = Instant::now();
    let frame = runtime
        .run_frame_at(Constraints::tight(Size::new(400., 400.)), start)
        .unwrap()
        .0;
    let root = runtime.tree().root().unwrap();
    let direct_passes = renderer.counters().projective_affine_direct_passes;
    let image = renderer
        .capture_layer_image(
            &runtime
                .tree_mut()
                .record_repaint_boundary_for_image(root, 1.)
                .unwrap(),
        )
        .unwrap();
    assert!(
        renderer.counters().projective_affine_direct_passes > direct_passes,
        "plain magnified pieces must preserve direct vector paint",
    );
    let pixel = |x: u32, y: u32| {
        let first = (4 * (y * image.width + x)) as usize;
        <[u8; 4]>::try_from(&image.rgba8[first..first + 4]).unwrap()
    };
    let mut actual = Vec::new();
    let mut expected = Vec::new();
    for (x, y, color) in [
        (200, 150, [0, 255, 0, 128]),
        (200, 154, [0, 255, 0, 128]),
        (200, 155, [0, 255, 0, 255]),
        (200, 158, [0, 255, 0, 255]),
        (127, 158, [0, 255, 0, 255]),
        (200, 185, [0, 0, 255, 255]),
        (200, 244, [0, 0, 255, 255]),
        (200, 248, [255, 255, 0, 128]),
        (127, 185, [0, 0, 255, 255]),
        (124, 185, [0, 0, 0, 0]),
    ] {
        actual.push((x, y, pixel(x, y)));
        expected.push((x, y, color));
    }
    let opacity: Vec<_> = frame
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushOpacity { alpha, .. } => Some(*alpha),
            _ => None,
        })
        .collect();
    assert_eq!((actual, opacity), (expected, vec![128. / 255.]));

    let mut tap = |x, y, ms: u64| {
        for (i, phase, buttons) in [
            (0, PointerPhase::Down, PRIMARY_POINTER_BUTTON),
            (1, PointerPhase::Up, 0),
        ] {
            let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                buttons,
                Offset::new(x, y),
                phase,
                start + Duration::from_millis(ms + i),
            ));
        }
    };
    // Flutter paints the magnified wings but retains the cylindrical
    // touch plane, so the opaque edge samples are not hit targets.
    tap(127., 158., 10);
    tap(127., 185., 20);
    assert!(taps.borrow().is_empty());
    tap(200., 158., 30);
    tap(200., 185., 40);
    assert_eq!(*taps.borrow(), [1, 2]);
    assert_eq!(controller.offset(), 106.);
}
