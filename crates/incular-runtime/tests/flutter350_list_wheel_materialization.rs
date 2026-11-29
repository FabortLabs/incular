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
