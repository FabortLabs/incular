use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, FixedExtentScrollController, ListWheelScrollView, SizedBox, WheelChildDelegate,
    WheelProjection, Widget, internal::Key,
};

fn row_key(index: usize) -> Key {
    Key::Value(77_000 + index as u64)
}

fn row(index: usize, width: f32) -> Widget {
    Widget::from(SizedBox::new().width(width).height(100.)).with_key(row_key(index))
}

fn scene(
    fixed: &FixedExtentScrollController,
    delegate: WheelChildDelegate<Widget>,
    squeeze: f32,
) -> Widget {
    let mut wheel = ListWheelScrollView::new(fixed.controller(), 100., delegate);
    wheel.viewport_mut().set_projection(WheelProjection {
        squeeze,
        ..WheelProjection::default()
    });
    Directionality::new(TextDirection::Ltr, wheel).into()
}

fn frame(runtime: &mut Runtime, time: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), time)
        .unwrap();
}

fn mounted(runtime: &Runtime, count: usize) -> Vec<usize> {
    (0..count)
        .filter(|&index| runtime.tree().element_with_key(&row_key(index)).is_some())
        .collect()
}

#[test]
fn revisiting_wheel_items_does_not_reinvoke_the_active_builder() {
    let fixed = FixedExtentScrollController::default();
    let calls = Rc::new(RefCell::new(BTreeMap::new()));
    let sink = calls.clone();
    let delegate = WheelChildDelegate::builder(None, move |index| {
        *sink.borrow_mut().entry(index).or_insert(0) += 1;
        Some(row(index, 400.))
    });
    let mut runtime = Runtime::new(scene(&fixed, delegate.clone(), 1.)).unwrap();
    let start = Instant::now();
    let ms = Duration::from_millis;
    frame(&mut runtime, start);
    for (time, index) in [(16, 100), (32, 200), (48, 100)] {
        assert!(fixed.jump_to_item(index, 100.));
        frame(&mut runtime, start + ms(time));
        assert!(runtime.tree().element_with_key(&row_key(index)).is_some());
    }
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(&fixed, delegate, 2.))
        .unwrap();
    frame(&mut runtime, start + ms(64));
    let calls = calls.borrow();
    assert_eq!(calls.get(&100), Some(&1));
    assert_eq!(calls.get(&200), Some(&1));
    assert!(calls.values().all(|&count| count == 1), "{calls:?}");

    let replacement_calls = Rc::new(RefCell::new(Vec::new()));
    let sink = replacement_calls.clone();
    let replacement = WheelChildDelegate::builder(None, move |index| {
        sink.borrow_mut().push(index);
        Some(row(index, 200.))
    });
    runtime
        .schedule_update(root, scene(&fixed, replacement, 2.))
        .unwrap();
    frame(&mut runtime, start + ms(80));
    assert!(replacement_calls.borrow().contains(&100));
    let tree = runtime.tree();
    let element = tree.element_with_key(&row_key(100)).unwrap();
    let actual = tree.element_bounds(element).unwrap();
    assert_eq!((actual.origin.x, actual.size.width), (300., 200.));
}

#[test]
fn only_the_exact_window_is_mounted_and_squeeze_expands_it() {
    let fixed = FixedExtentScrollController::default();
    let rows = WheelChildDelegate::children((0..16).map(|index| row(index, 400.)).collect());
    let mut runtime = Runtime::new(scene(&fixed, rows, 1.)).unwrap();
    let start = Instant::now();
    let ms = Duration::from_millis;
    frame(&mut runtime, start);
    assert_eq!(mounted(&runtime, 16), (0..4).collect::<Vec<_>>());
    assert!(fixed.jump_to_item(8, 100.));
    frame(&mut runtime, start + ms(16));
    assert_eq!(mounted(&runtime, 16), (5..12).collect::<Vec<_>>());
    assert!(fixed.jump_to_item(15, 100.));
    frame(&mut runtime, start + ms(32));
    assert_eq!(mounted(&runtime, 16), (12..16).collect::<Vec<_>>());

    let fixed = FixedExtentScrollController::new(10);
    let rows = WheelChildDelegate::children((0..20).map(|index| row(index, 400.)).collect());
    let mut runtime = Runtime::new(scene(&fixed, rows.clone(), 1.)).unwrap();
    frame(&mut runtime, start);
    assert_eq!(mounted(&runtime, 20), (7..14).collect::<Vec<_>>());
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(&fixed, rows, 2.))
        .unwrap();
    frame(&mut runtime, start + ms(16));
    assert_eq!(mounted(&runtime, 20), (4..17).collect::<Vec<_>>());
}

#[test]
fn updating_active_row_width_recomputes_the_center_position() {
    let fixed = FixedExtentScrollController::default();
    let build = |width| {
        scene(
            &fixed,
            WheelChildDelegate::children(vec![row(0, width)]),
            1.,
        )
    };
    let mut runtime = Runtime::new(build(200.)).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start);
    let root = runtime.tree().root().unwrap();
    let row = runtime.tree().element_with_key(&row_key(0)).unwrap();
    for (time, width) in [(0, 200.), (16, 100.), (32, 300.)] {
        if time != 0 {
            runtime.schedule_update(root, build(width)).unwrap();
            frame(&mut runtime, start + Duration::from_millis(time));
        }
        assert_eq!(runtime.tree().element_with_key(&row_key(0)), Some(row));
        let shape = runtime.tree().element_bounds(row).unwrap();
        assert_eq!(shape.origin, Offset::new((800. - width) / 2., 250.));
        assert_eq!(shape.size, Size::new(width, 100.));
    }
}

#[test]
fn replacing_wheel_builder_materializes_the_new_child_without_replacing_the_old_row() {
    let fixed = FixedExtentScrollController::default();
    let build = |count| {
        scene(
            &fixed,
            WheelChildDelegate::builder(Some(count), |index| Some(row(index, 400.))),
            1.,
        )
    };
    let mut runtime = Runtime::new(build(1)).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start);
    assert_eq!(mounted(&runtime, 3), [0]);
    let root = runtime.tree().root().unwrap();
    let first = runtime.tree().element_with_key(&row_key(0)).unwrap();
    runtime.schedule_update(root, build(2)).unwrap();
    frame(&mut runtime, start + Duration::from_millis(16));
    assert_eq!(mounted(&runtime, 3), [0, 1]);
    assert_eq!(runtime.tree().element_with_key(&row_key(0)), Some(first));
}

fn touch(
    runtime: &mut Runtime,
    when: Instant,
    phase: incular_core::PointerPhase,
    position: Offset,
) {
    use incular_core::{
        InputEvent, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
    };
    let held = matches!(phase, PointerPhase::Down | PointerPhase::Move);
    let _ = runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 2,
            kind: PointerDeviceKind::Touch,
            position,
            phase,
            buttons: if held { PRIMARY_POINTER_BUTTON } else { 0 },
            button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                .then_some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::default(),
        },
        when,
    );
}

#[test]
fn shrinking_a_delegate_while_a_drag_is_held_reconciles_the_actual_wheel_window() {
    use incular_core::PointerPhase;
    let fixed = FixedExtentScrollController::new(2);
    let scene = |size| {
        let delegate = WheelChildDelegate::builder(Some(size), |index| Some(row(index, 400.)));
        let view = ListWheelScrollView::new(fixed.controller(), 400., delegate);
        Directionality::new(TextDirection::Ltr, view).into()
    };
    let mut runtime = Runtime::new(scene(5)).unwrap();
    let start = Instant::now();
    let ms = Duration::from_millis;

    frame(&mut runtime, start);
    assert_eq!(mounted(&runtime, 5), [1, 2, 3]);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(2)).unwrap();
    frame(&mut runtime, start + ms(16));
    assert_eq!(mounted(&runtime, 5), [0, 1]);
    runtime.schedule_update(root, scene(5)).unwrap();
    frame(&mut runtime, start + ms(32));
    assert_eq!(mounted(&runtime, 5), [0, 1, 2]);

    touch(
        &mut runtime,
        start + ms(40),
        PointerPhase::Down,
        Offset::new(10., 10.),
    );
    touch(
        &mut runtime,
        start + ms(56),
        PointerPhase::Move,
        Offset::new(10., -1_190.),
    );
    frame(&mut runtime, start + ms(56));
    assert_eq!(mounted(&runtime, 5), [3, 4]);
    assert_eq!(fixed.selected_item(400.), 4);
    runtime.schedule_update(root, scene(2)).unwrap();
    frame(&mut runtime, start + ms(72));
    assert_eq!(mounted(&runtime, 5), [0, 1]);
    assert_eq!(fixed.selected_item(400.), 1);
    touch(
        &mut runtime,
        start + ms(88),
        PointerPhase::Up,
        Offset::new(10., -1_190.),
    );
}

#[test]
fn a_fast_fling_from_the_start_of_a_bounded_builder_does_not_leave_its_first_item() {
    use incular_config::TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    use incular_core::PointerPhase;
    use incular_widgets::{ScrollBehavior, ScrollConfiguration};

    for platform in [Android, Fuchsia, Ios, Linux, MacOs, Windows] {
        let fixed = FixedExtentScrollController::default();
        let behavior = ScrollBehavior::new().platform(platform);
        let delegate =
            WheelChildDelegate::builder(None, |index| (index <= 5).then(|| row(index, 400.)));
        let mut view = ListWheelScrollView::new(fixed.controller(), 400., delegate);
        view.viewport_mut()
            .set_physics(behavior.get_scroll_physics().fixed_extent_snapping(400.));
        let view = ScrollConfiguration::new(view).behavior(behavior);
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
        let start = Instant::now();
        let ms = Duration::from_millis;
        frame(&mut runtime, start);
        assert_eq!(mounted(&runtime, 6), [0, 1]);
        assert_eq!(fixed.selected_item(400.), 0);
        touch(
            &mut runtime,
            start + ms(10),
            PointerPhase::Down,
            Offset::new(400., 300.),
        );
        for step in 1..=50 {
            touch(
                &mut runtime,
                start + ms(10 + step * 100),
                PointerPhase::Move,
                Offset::new(400., 300. + 800. * step as f32),
            );
        }
        touch(
            &mut runtime,
            start + ms(5_011),
            PointerPhase::Up,
            Offset::new(400., 40_300.),
        );
        assert_eq!(fixed.selected_item(400.), 0, "{platform:?}");
    }
}

#[test]
fn a_missing_row_constrains_the_trailing_limit_of_a_lazy_wheel() {
    let fixed = FixedExtentScrollController::new(3);
    let requested = Rc::new(RefCell::new(Vec::new()));
    let sink = requested.clone();
    let delegate = WheelChildDelegate::builder(None, move |index| {
        sink.borrow_mut().push(index);
        (index <= 5).then(|| row(index, 200.))
    });
    let mut runtime = Runtime::new(scene(&fixed, delegate, 1.)).unwrap();
    let t = Instant::now();
    let ms = Duration::from_millis;
    frame(&mut runtime, t);
    assert_eq!(fixed.selected_item(100.), 3);
    assert_eq!(fixed.controller().offset(), 300.);
    assert!(requested.borrow().contains(&6));
    assert_eq!(fixed.controller().max_offset(), 500.);

    assert!(fixed.jump_to_item(20, 100.));
    for stamp in [16, 32, 50, 100, 200, 400, 1_000, 2_000] {
        frame(&mut runtime, t + ms(stamp));
    }
    assert_eq!(fixed.selected_item(100.), 5);
    assert_eq!(fixed.controller().offset(), 500.);
    let tree = runtime.tree();
    let last = tree.element_with_key(&row_key(5)).unwrap();
    let rect = tree.element_bounds(last).unwrap();
    assert_eq!(rect.origin, Offset::new(300., 250.));
}

#[test]
fn jumping_past_an_unmeasured_lazy_boundary_searches_the_prefix_without_a_linear_scan() {
    let fixed = FixedExtentScrollController::default();
    let requested = Rc::new(RefCell::new(Vec::new()));
    let sink = requested.clone();
    let delegate = WheelChildDelegate::builder(None, move |index| {
        sink.borrow_mut().push(index);
        (index <= 5).then(|| row(index, 200.))
    });
    let mut runtime = Runtime::new(scene(&fixed, delegate, 1.)).unwrap();
    let t = Instant::now();
    frame(&mut runtime, t);
    assert!(fixed.controller().max_offset().is_infinite());
    assert!(fixed.jump_to_item(10_000, 100.));
    for millis in [16, 32, 64, 120, 500, 1_000, 2_000, 4_000] {
        frame(&mut runtime, t + Duration::from_millis(millis));
    }
    assert_eq!(fixed.controller().max_offset(), 500.);
    assert_eq!(fixed.controller().offset(), 500.);
    assert_eq!(fixed.selected_item(100.), 5);
    assert!(runtime.tree().element_with_key(&row_key(5)).is_some());
    assert!(
        requested.borrow().len() < 32,
        "requests: {:?}",
        requested.borrow()
    );
}

#[test]
fn headless_and_mounted_wheels_publish_discovered_limits_on_the_same_pass() {
    use incular_widgets::ListWheelViewport;

    let controller = FixedExtentScrollController::new(3);
    let mut viewport = ListWheelViewport::new(
        controller.controller(),
        100.,
        WheelChildDelegate::builder(None, |index| (index <= 5).then_some(index)),
    );
    let result = viewport.layout(Size::new(800., 600.)).unwrap();
    assert_eq!(result.max_scroll_extent, 500.);
    assert_eq!(controller.controller().max_offset(), 500.);
    assert_eq!(controller.controller().offset(), 300.);
    assert_eq!(result.selected_index, Some(3));
}
