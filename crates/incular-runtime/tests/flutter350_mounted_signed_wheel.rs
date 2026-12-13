use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::Constraints;
use incular_core::{Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Rect, Size};
use incular_rendering::DisplayList;
use incular_runtime::Runtime;
use incular_widgets::{
    CustomPaint, CustomPainter, RawPointerEvent, SignedWheelViewport, SizedBox, Widget,
    internal::Key,
};

fn key(index: i64) -> Key {
    Key::Value(index as u64)
}

fn frame(runtime: &mut Runtime, at: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), at)
        .unwrap();
}

#[test]
fn mounted_infinite_builder_centers_items_negative_and_positive_1000() {
    let wheel = SignedWheelViewport::new(0, 100., |index| {
        Some(Widget::from(SizedBox::new().width(400.).height(100.)).with_key(key(index)))
    });
    let controller = wheel.controller();
    let mut runtime = Runtime::new(wheel.into()).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start);
    assert!(controller.attachment_id().is_some());
    assert_eq!(controller.signed_fixed_selected_item(), Some(0));
    for (step, (offset, wanted)) in [(-100_000., -1000), (100_000., 1000)]
        .into_iter()
        .enumerate()
    {
        assert!(controller.jump_to(offset));
        frame(
            &mut runtime,
            start + Duration::from_millis(16 * (step as u64 + 1)),
        );
        let tree = runtime.tree();
        let row = tree.element_with_key(&key(wanted)).unwrap();
        assert_eq!(
            tree.element_bounds(row),
            Some(Rect::from_origin_size(
                Offset::new(200., 250.),
                Size::new(400., 100.)
            )),
        );
        assert_eq!(controller.offset(), offset);
        assert_eq!(controller.signed_fixed_selected_item(), Some(wanted));
    }
}

struct Painter(i64, Rc<RefCell<Vec<i64>>>);
impl CustomPainter for Painter {
    fn paint(&self, _: Size) -> DisplayList {
        self.1.borrow_mut().push(self.0);
        DisplayList::default()
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

#[test]
fn negative_only_builder_paints_signed_rows_and_flings_to_both_discovered_limits() {
    let painted = Rc::new(RefCell::new(Vec::new()));
    let observed = painted.clone();
    let wheel = SignedWheelViewport::new(-10, 100., move |index| {
        (-15..=-5).contains(&index).then(|| {
            let painter =
                CustomPaint::from_painter(Size::new(400., 100.), Painter(index, observed.clone()));
            Widget::from(SizedBox::new().width(400.).height(100.).child(painter))
                .with_key(key(index))
        })
    });
    let controller = wheel.controller();
    let mut runtime = Runtime::new(wheel.into()).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start);
    assert_eq!(*painted.borrow(), [-13, -12, -11, -10, -9, -8, -7]);
    assert_eq!(controller.signed_fixed_selected_item(), Some(-10));
    for (pointer, delay, direction, stop, offset) in
        [(1, 10, 1., -15, -1500.), (2, 3000, -1., -5, -500.)]
    {
        let begin = start + Duration::from_millis(delay);
        let send = |runtime: &mut Runtime, phase, y, step| {
            let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
                pointer,
                0,
                PointerDeviceKind::Touch,
                if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                Offset::new(400., y),
                phase,
                begin + Duration::from_millis(step),
            ));
        };
        send(&mut runtime, PointerPhase::Down, 300., 0);
        for step in 1..=50 {
            send(
                &mut runtime,
                PointerPhase::Move,
                300. + direction * 20. * step as f32,
                step * 20,
            );
            frame(&mut runtime, begin + Duration::from_millis(step * 20));
        }
        send(
            &mut runtime,
            PointerPhase::Up,
            300. + direction * 1000.,
            1020,
        );
        for ms in (1020..2500).step_by(16) {
            frame(&mut runtime, begin + Duration::from_millis(ms));
        }
        assert_eq!(controller.signed_fixed_selected_item(), Some(stop));
        assert_eq!(controller.offset(), offset);
    }
    assert_eq!(
        (controller.min_offset(), controller.max_offset()),
        (-1500., -500.)
    );
}

#[test]
fn mounted_signed_builder_never_builds_a_revisited_index_twice() {
    use std::collections::BTreeMap;

    let requested = Rc::new(RefCell::new(BTreeMap::new()));
    let expected = requested.clone();
    let wheel = SignedWheelViewport::new(0, 100., move |index| {
        *expected.borrow_mut().entry(index).or_insert(0) += 1;
        Some(Widget::from(SizedBox::new().width(400.).height(100.)).with_key(key(index)))
    });
    let controller = wheel.controller();
    let mut runtime = Runtime::new(wheel.into()).unwrap();
    let time = Instant::now();
    frame(&mut runtime, time);
    assert_eq!(requested.borrow().len(), 7);
    for (frame_no, (offset, index, distinct)) in [
        (-10_000., -100, 14),
        (10_000., 100, 21),
        (-10_000., -100, 21),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(controller.jump_to(offset));
        frame(
            &mut runtime,
            time + Duration::from_millis((frame_no as u64 + 1) * 16),
        );
        assert!(runtime.tree().element_with_key(&key(index)).is_some());
        let calls = requested.borrow();
        assert_eq!(calls.len(), distinct);
        assert!(calls.values().all(|&count| count == 1), "{calls:?}");
    }
}

#[test]
fn looping_wheel_reuses_the_first_row_both_before_and_after_the_wrap() {
    let rows = (0..10)
        .map(|index| Widget::from(SizedBox::new().width(400.).height(100.)).with_key(key(index)))
        .collect();
    let wheel = SignedWheelViewport::looping(0, 100., rows);
    let controller = wheel.controller();
    let mut runtime = Runtime::new(wheel.into()).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start);
    let origin_of = |runtime: &Runtime, index| {
        let tree = runtime.tree();
        let row = tree.element_with_key(&key(index)).unwrap();
        tree.element_bounds(row).unwrap().origin
    };
    let assert_projected = |runtime: &Runtime| {
        let center = origin_of(runtime, 0);
        let preceding = origin_of(runtime, 9);
        assert!(
            (center.x - 200.).abs() < 0.001 && (center.y - 250.).abs() < 0.001,
            "{center:?}"
        );
        assert!(
            (preceding.x - 200.25946).abs() < 0.001 && (preceding.y - 154.3476).abs() < 0.001,
            "{preceding:?}"
        );
        let tree = runtime.tree();
        let previous = tree.element_with_key(&key(9)).unwrap();
        let corner = tree
            .element_local_to_global(previous, Offset::ZERO, None)
            .unwrap();
        assert!(
            (corner.x - 210.137_39).abs() < 0.001 && (corner.y - 154.3476).abs() < 0.001,
            "{corner:?}"
        );
    };
    assert_projected(&runtime);
    for (step, (offset, logical_item)) in [(1000., 10), (-1000., -10)].into_iter().enumerate() {
        assert!(controller.jump_to(offset));
        frame(
            &mut runtime,
            start + Duration::from_millis(16 * (step as u64 + 1)),
        );
        assert_projected(&runtime);
        assert_eq!(controller.signed_fixed_selected_item(), Some(logical_item));
    }
}

#[test]
fn an_empty_loop_has_no_rows_or_scroll_range() {
    let wheel = SignedWheelViewport::<Widget>::looping(0, 100., Vec::new());
    let controller = wheel.controller();
    let mut runtime = Runtime::new(wheel.into()).unwrap();
    frame(&mut runtime, Instant::now());
    let tree = runtime.tree();
    assert!(tree.children(tree.root().unwrap()).unwrap().is_empty());
    assert_eq!(
        (
            controller.min_offset(),
            controller.offset(),
            controller.max_offset()
        ),
        (0., 0., 0.)
    );
}

#[test]
fn looping_callback_maps_labels_without_deduplicating_different_turns() {
    use incular_widgets::ChangeReportingBehavior;

    let mut wheel = SignedWheelViewport::looping(
        0,
        100.,
        (0..10).map(|_| Widget::from(SizedBox::expand())).collect(),
    );
    let observed = Rc::new(RefCell::new(Vec::new()));
    let callbacks = observed.clone();
    wheel.set_selection_callback(
        ChangeReportingBehavior::OnScrollUpdate,
        Some(move |row| callbacks.borrow_mut().push(row)),
    );
    let controller = wheel.controller();
    let mut runtime = Runtime::new(wheel.into()).unwrap();
    let time = Instant::now();
    frame(&mut runtime, time);
    assert!(observed.borrow().is_empty());
    for (step, row) in [-1, 9, 10, 10].into_iter().enumerate() {
        let _ = controller.jump_to(row as f32 * 100.);
        frame(
            &mut runtime,
            time + Duration::from_millis(16 * (step as u64 + 1)),
        );
        assert_eq!(controller.signed_fixed_selected_item(), Some(row));
    }
    assert_eq!(*observed.borrow(), [9, 9, 0]);
}

#[test]
fn signed_end_callback_reports_the_item_only_after_the_drag_settles() {
    use incular_widgets::ChangeReportingBehavior;

    let mut wheel = SignedWheelViewport::new(-10, 100., |_| Some(Widget::from(SizedBox::expand())));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let callbacks = observed.clone();
    wheel.set_selection_callback(
        ChangeReportingBehavior::OnScrollEnd,
        Some(move |row| callbacks.borrow_mut().push(row)),
    );
    let controller = wheel.controller();
    let mut runtime = Runtime::new(wheel.into()).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start);
    assert!(observed.borrow().is_empty());
    let send = |runtime: &mut Runtime, phase, y, millis| {
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            Offset::new(400., y),
            phase,
            start + Duration::from_millis(millis),
        ));
    };
    send(&mut runtime, PointerPhase::Down, 300., 10);
    send(&mut runtime, PointerPhase::Move, 490., 150);
    frame(&mut runtime, start + Duration::from_millis(150));
    assert_eq!(controller.signed_fixed_selected_item(), Some(-12));
    assert!(observed.borrow().is_empty());
    send(&mut runtime, PointerPhase::Up, 490., 250);
    for millis in (250..1500).step_by(16) {
        frame(&mut runtime, start + Duration::from_millis(millis));
    }
    assert!((controller.offset() - (-1200.)).abs() < 1.);
    assert_eq!(*observed.borrow(), [-12]);
}
