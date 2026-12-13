use std::time::{Duration, Instant};

use incular_config::{Clip, Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{ClipCoverage, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    ColoredBox, Directionality, FixedExtentScrollController, ListWheelScrollView, SizedBox,
    WheelChildDelegate, WheelConfigError, WheelProjection, Widget, internal::Key,
};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};
const WHEEL: Key = Key::Value(9910);

fn wrap(wheel: ListWheelScrollView<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, Widget::from(wheel).with_key(WHEEL)).into()
}

#[test]
fn wheel_paints_with_its_default_and_updated_clip_on_the_same_render_object() {
    let controller = FixedExtentScrollController::default();
    let scene = |clip, extent| {
        let mut wheel = ListWheelScrollView::new(
            controller.controller(),
            extent,
            WheelChildDelegate::children(vec![
                ColoredBox::new(Color::WHITE, SizedBox::expand()).into(),
            ]),
        );
        if let Some(clip) = clip {
            wheel.viewport_mut().set_rendering_policy(false, clip);
        }
        wrap(wheel)
    };
    let mut runtime = Runtime::new(scene(None, 2_000.)).unwrap();
    let viewport = Rect::from_origin_size(Offset::ZERO, SIZE);
    let clips = |display: &incular_rendering::DisplayList| {
        display
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushClip { rect } if *rect == viewport => {
                    Some(ClipCoverage::HardEdge)
                }
                PaintCommand::PushClipRRect {
                    rrect, coverage, ..
                } if rrect.rect == viewport => Some(*coverage),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let now = Instant::now();
    let first = runtime
        .run_frame_at(Constraints::tight(SIZE), now)
        .unwrap()
        .0;
    let element = runtime.tree().element_with_key(&WHEEL).unwrap();
    let render = runtime.tree().render_id(element).unwrap();
    assert_eq!(clips(&first), [ClipCoverage::HardEdge]);
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(Some(Clip::AntiAlias), 2_000.))
        .unwrap();
    let second = runtime
        .run_frame_at(Constraints::tight(SIZE), now + Duration::from_millis(16))
        .unwrap()
        .0;
    assert_eq!(runtime.tree().render_id(element), Some(render));
    assert_eq!(clips(&second), [ClipCoverage::AntiAlias]);

    for (time, policy, extent, expected) in [
        (32, Some(Clip::None), 2_000., vec![]),
        (48, None, 50., vec![]),
        (64, None, 2_000., vec![ClipCoverage::HardEdge]),
    ] {
        runtime
            .schedule_update(root, scene(policy, extent))
            .unwrap();
        let paint = runtime
            .run_frame_at(Constraints::tight(SIZE), now + Duration::from_millis(time))
            .unwrap()
            .0;
        assert_eq!(runtime.tree().render_id(element), Some(render));
        assert_eq!(clips(&paint), expected);
    }
}

#[test]
fn an_empty_wheel_still_has_the_full_viewport_geometry() {
    let controller = FixedExtentScrollController::default();
    let wheel = ListWheelScrollView::new(
        controller.controller(),
        50.,
        WheelChildDelegate::children(vec![]),
    );
    let mut runtime = Runtime::new(wrap(wheel)).unwrap();
    runtime
        .run_frame_at(Constraints::tight(SIZE), Instant::now())
        .unwrap();
    let element = runtime.tree().element_with_key(&WHEEL).unwrap();
    assert_eq!(
        runtime.tree().element_bounds(element),
        Some(Rect::from_origin_size(Offset::ZERO, SIZE))
    );
}

#[test]
fn wheel_rejects_nonpositive_projection_and_magnification_and_invalid_opacity() {
    assert_eq!(
        WheelProjection::try_new(-2., 0.003, 0., 1.),
        Err(WheelConfigError::InvalidDiameterRatio),
    );
    let mut wheel = ListWheelScrollView::<Widget>::new(
        FixedExtentScrollController::default().controller(),
        20.,
        WheelChildDelegate::children(vec![]),
    );
    assert_eq!(
        wheel.viewport_mut().try_set_magnifier(true, -1.),
        Err(WheelConfigError::InvalidMagnification)
    );
    for invalid in [-1., 2.] {
        assert_eq!(
            wheel
                .viewport_mut()
                .try_set_over_under_center_opacity(invalid),
            Err(WheelConfigError::InvalidOpacity)
        );
    }
    assert!(
        wheel
            .viewport_mut()
            .try_set_over_under_center_opacity(0.)
            .is_ok()
    );
    let mut runtime = Runtime::new(wrap(wheel)).unwrap();
    runtime
        .run_frame_at(Constraints::tight(SIZE), Instant::now())
        .unwrap();
}

#[test]
fn a_fixed_extent_controller_notifies_once_across_mount_and_unmount() {
    use incular_widgets::ClipRect;
    use std::{cell::Cell, rc::Rc};

    let attached = Rc::new(Cell::new(0));
    let detached = Rc::new(Cell::new(0));
    let attach = attached.clone();
    let detach = detached.clone();
    let fixed = FixedExtentScrollController::default()
        .with_on_attach(move |_| attach.set(attach.get() + 1))
        .with_on_detach(move |_| detach.set(detach.get() + 1));
    let wheel = ListWheelScrollView::new(
        fixed.controller(),
        50.,
        WheelChildDelegate::children(vec![]),
    );
    let mut runtime = Runtime::new(ClipRect::new(wrap(wheel)).into()).unwrap();
    let t = Instant::now();
    let viewport = Constraints::tight(SIZE);
    for time in [0, 16, 32] {
        runtime
            .run_frame_at(viewport, t + Duration::from_millis(time))
            .unwrap();
    }
    assert_eq!((attached.get(), detached.get()), (1, 0));
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, ClipRect::new(SizedBox::shrink()).into())
        .unwrap();
    runtime
        .run_frame_at(viewport, t + Duration::from_millis(48))
        .unwrap();
    assert_eq!((attached.get(), detached.get()), (1, 1));
}

#[test]
fn fixed_extent_page_storage_restores_the_centered_item_unless_disabled() {
    use incular_core::UniqueKey;
    use incular_widgets::{KeyedSubtree, PageStorage, PageStorageBucket, PageStorageKey};

    let storage = PageStorageBucket::default();
    let key = PageStorageKey::new("ListWheelScrollView");
    let row_key = |index: usize| Key::Value(19_000 + index as u64);
    let scene = |fixed: &FixedExtentScrollController| {
        let rows: Vec<Widget> = (0..100)
            .map(|index| {
                Widget::from(SizedBox::new().width(400.).height(100.)).with_key(row_key(index))
            })
            .collect();
        let wheel =
            ListWheelScrollView::new(fixed.controller(), 100., WheelChildDelegate::children(rows));
        let wheel = Widget::from(wheel).with_key(Key::from(UniqueKey::new().id()));
        let child = Directionality::new(TextDirection::Ltr, KeyedSubtree::new(key.clone(), wheel));
        Widget::from(PageStorage::with_bucket(storage.clone(), child))
    };
    let check = |runtime: &Runtime, fixed: &FixedExtentScrollController, expected_item| {
        assert_eq!(fixed.selected_item(100.), expected_item);
        assert_eq!(fixed.controller().offset(), expected_item as f32 * 100.);
        let tree = runtime.tree();
        let row = tree.element_with_key(&row_key(expected_item)).unwrap();
        assert_eq!(
            tree.element_bounds(row).unwrap().origin,
            Offset::new(200., 250.)
        );
    };

    let first = FixedExtentScrollController::new(2);
    let t = Instant::now();
    let ms = Duration::from_millis;
    let viewport = Constraints::tight(SIZE);
    let mut runtime = Runtime::new(scene(&first)).unwrap();
    runtime.run_frame_at(viewport, t).unwrap();
    check(&runtime, &first, 2);
    assert!(first.jump_to_item(20, 100.));
    runtime.run_frame_at(viewport, t + ms(16)).unwrap();
    check(&runtime, &first, 20);

    let second = FixedExtentScrollController::new(25);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(&second)).unwrap();
    runtime.run_frame_at(viewport, t + ms(32)).unwrap();
    check(&runtime, &second, 20);

    let third = FixedExtentScrollController::new(10).with_keep_scroll_offset(false);
    runtime.schedule_update(root, scene(&third)).unwrap();
    runtime.run_frame_at(viewport, t + ms(48)).unwrap();
    check(&runtime, &third, 10);
}

#[test]
fn a_wheel_fills_its_parent_and_enforces_each_rows_item_extent() {
    let controller = FixedExtentScrollController::default();
    let viewport = Constraints::tight(SIZE);
    for count in [1, 100] {
        let rows = (0..count)
            .map(|_| Widget::from(SizedBox::new().height(50.)))
            .collect();
        let wheel = ListWheelScrollView::new(
            controller.controller(),
            50.,
            WheelChildDelegate::children(rows),
        );
        let mut runtime = Runtime::new(wrap(wheel)).unwrap();
        runtime.run_frame_at(viewport, Instant::now()).unwrap();
        let tree = runtime.tree();
        let wheel = tree.element_with_key(&WHEEL).unwrap();
        assert_eq!(
            tree.element_bounds(wheel),
            Some(Rect::from_origin_size(Offset::ZERO, SIZE))
        );
    }

    let key = Key::Value(6611);
    let child = SizedBox::new()
        .width(200.)
        .height(200.)
        .child(ColoredBox::new(Color::WHITE, SizedBox::expand()));
    let child = Widget::from(child).with_key(key.clone());
    let wheel = ListWheelScrollView::new(
        controller.controller(),
        50.,
        WheelChildDelegate::children(vec![child]),
    );
    let mut runtime = Runtime::new(wrap(wheel)).unwrap();
    let paint = runtime.run_frame_at(viewport, Instant::now()).unwrap().0;
    let tree = runtime.tree();
    let child = tree.element_with_key(&key).unwrap();
    assert_eq!(
        tree.render_size(tree.render_id(child).unwrap()),
        Some(Size::new(200., 50.))
    );
    assert!(paint.expanded().commands().iter().any(|n| matches!(
        n,
        PaintCommand::Rect {
            color: Color::WHITE,
            ..
        }
    )));
}

#[test]
fn a_fixed_extent_controller_reports_its_configured_debug_label() {
    let fixed = FixedExtentScrollController::default().with_debug_label("MyCustomWidget");
    assert_eq!(fixed.debug_label(), Some("MyCustomWidget"));
    assert!(fixed.to_string().contains("MyCustomWidget"));
    assert!(format!("{fixed:?}").contains("MyCustomWidget"));
}

fn painted_wheel_rows(runtime: &mut Runtime, at: Instant) -> Vec<u8> {
    runtime
        .run_frame_at(Constraints::tight(SIZE), at)
        .unwrap()
        .0
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } if color.green == 83 && color.blue == 217 => {
                Some(color.red)
            }
            _ => None,
        })
        .collect()
}

fn traced_color_rows(count: u8) -> WheelChildDelegate<Widget> {
    WheelChildDelegate::children(
        (0..count)
            .map(|index| {
                Widget::from(ColoredBox::new(
                    Color::rgba(index, 83, 217, 255),
                    SizedBox::expand(),
                ))
            })
            .collect(),
    )
}

fn paint_scene(fixed: &FixedExtentScrollController, extent: f32) -> Widget {
    wrap(ListWheelScrollView::new(
        fixed.controller(),
        extent,
        traced_color_rows(100),
    ))
}

fn mounted_paint_trace(initial: f32, count: u8) -> (incular_scroll::ScrollController, Runtime) {
    let controller = incular_scroll::ScrollController::new().with_initial_scroll_offset(initial);
    let runtime = Runtime::new(wrap(ListWheelScrollView::new(
        controller.clone(),
        100.,
        traced_color_rows(count),
    )))
    .unwrap();
    (controller, runtime)
}

#[test]
fn ordinary_controller_paints_from_first_to_last_center_in_row_order() {
    let (controller, mut runtime) = mounted_paint_trace(0., 100);
    let start = Instant::now();
    for (frame, offset, expected) in [
        (0, 0., &[0, 1, 2, 3][..]),
        (1, 1_000., &[7, 8, 9, 10, 11, 12, 13]),
        (2, 9_900., &[96, 97, 98, 99]),
    ] {
        if frame != 0 {
            assert!(controller.jump_to(offset));
        }
        assert_eq!(
            painted_wheel_rows(&mut runtime, start + Duration::from_millis(frame * 16)),
            expected,
        );
        assert_eq!(controller.offset(), offset);
    }
}

#[test]
fn one_pixel_touch_drag_paints_the_row_entering_at_the_bottom() {
    use incular_core::{PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase};
    use incular_widgets::RawPointerEvent;

    let (controller, mut runtime) = mounted_paint_trace(50., 10);
    let start = Instant::now();
    assert_eq!(painted_wheel_rows(&mut runtime, start), [0, 1, 2, 3]);
    for (i, phase, y, buttons) in [
        (1, PointerPhase::Down, 300., PRIMARY_POINTER_BUTTON),
        (2, PointerPhase::Move, 299., PRIMARY_POINTER_BUTTON),
        (3, PointerPhase::Up, 299., 0),
    ] {
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            buttons,
            Offset::new(400., y),
            phase,
            start + Duration::from_millis(i),
        ));
    }
    assert_eq!(controller.offset(), 51.);
    assert_eq!(
        painted_wheel_rows(&mut runtime, start + Duration::from_millis(16)),
        [0, 1, 2, 3, 4],
    );
}

#[test]
fn wheel_paints_the_last_visible_pixel_but_not_an_exact_edge_contact() {
    let (controller, mut runtime) = mounted_paint_trace(250., 10);
    let start = Instant::now();
    for (frame, offset, expected) in [
        (0, 250., &[0, 1, 2, 3, 4, 5][..]),
        (1, 349., &[0, 1, 2, 3, 4, 5, 6]),
        (2, 350., &[1, 2, 3, 4, 5, 6]),
    ] {
        if frame != 0 {
            assert!(controller.jump_to(offset));
        }
        assert_eq!(
            painted_wheel_rows(&mut runtime, start + Duration::from_millis(frame * 16)),
            expected,
        );
        assert_eq!(controller.offset(), offset);
    }
}

#[test]
fn wheel_paints_even_a_subepsilon_overlap_at_its_bottom_edge() {
    use incular_rendering::DisplayList;
    use incular_widgets::{Align, Alignment, CustomPaint, CustomPainter};
    use std::{cell::RefCell, rc::Rc};

    struct TracePainter(u8, Rc<RefCell<Vec<u8>>>);
    impl CustomPainter for TracePainter {
        fn paint(&self, _: Size) -> DisplayList {
            self.1.borrow_mut().push(self.0);
            DisplayList::default()
        }

        fn should_repaint(&self, _: &Self) -> bool {
            false
        }
    }

    let controller = incular_scroll::ScrollController::new();
    let trace = Rc::new(RefCell::new(Vec::new()));
    let keys = |row| Key::Value(122_000 + u64::from(row));
    let rows = (0..4u8)
        .map(|row| {
            Widget::from(CustomPaint::from_painter(
                Size::ZERO,
                TracePainter(row, trace.clone()),
            ))
            .with_key(keys(row))
        })
        .collect();
    let wheel = wrap(ListWheelScrollView::new(
        controller.clone(),
        1.,
        WheelChildDelegate::children(rows),
    ));
    let scene = Align::new(
        Alignment::TOP_LEFT,
        SizedBox::new().width(100.).height(3.).child(wheel),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let start = Instant::now();
    let frame = |runtime: &mut Runtime, elapsed| {
        runtime
            .run_frame_at(
                Constraints::tight(SIZE),
                start + Duration::from_millis(elapsed),
            )
            .unwrap();
        std::mem::take(&mut *trace.borrow_mut())
    };

    assert_eq!(frame(&mut runtime, 0), [0, 1]);
    assert!(runtime.tree().element_with_key(&keys(2)).is_none());
    assert!(controller.jump_to(0.000005));
    // The entering child records paint even if its projected output is
    // wholly cropped. Existing retained pictures need not record again.
    assert_eq!(frame(&mut runtime, 16), [2]);
    assert!(runtime.tree().element_with_key(&keys(2)).is_some());
    assert!(controller.jump_to(0.));
    assert!(frame(&mut runtime, 32).is_empty());
    assert!(runtime.tree().element_with_key(&keys(2)).is_none());
}

#[test]
fn fixed_extent_initial_item_and_jump_select_the_exact_painted_rows() {
    let fixed = FixedExtentScrollController::new(10);
    let mut runtime = Runtime::new(paint_scene(&fixed, 100.)).unwrap();
    let t = Instant::now();
    assert_eq!(
        painted_wheel_rows(&mut runtime, t),
        [7, 8, 9, 10, 11, 12, 13]
    );
    assert_eq!(fixed.selected_item(100.), 10);
    assert!(fixed.jump_to_item(0, 100.));
    assert_eq!(
        painted_wheel_rows(&mut runtime, t + Duration::from_millis(16)),
        [0, 1, 2, 3]
    );
    assert_eq!(fixed.selected_item(100.), 0);
}

#[test]
fn fixed_extent_item_animation_uses_the_live_extent_and_completes_at_the_requested_item() {
    use incular_animation::Curves;

    let fixed = FixedExtentScrollController::with_item_extent(10, 25.);
    let ms = Duration::from_millis;
    assert!(
        fixed
            .animate_to_item(0, ms(1_000), Curves::LINEAR)
            .is_complete()
    );
    let mut runtime = Runtime::new(paint_scene(&fixed, 100.)).unwrap();
    let t = Instant::now();
    assert_eq!(
        painted_wheel_rows(&mut runtime, t),
        [7, 8, 9, 10, 11, 12, 13]
    );
    assert_eq!(fixed.controller().offset(), 1_000.);

    let completion = fixed.animate_to_item(0, ms(1_000), Curves::LINEAR);
    assert!(!completion.is_complete());
    painted_wheel_rows(&mut runtime, t + ms(16));
    assert_eq!(
        painted_wheel_rows(&mut runtime, t + ms(1_016)),
        [0, 1, 2, 3]
    );
    assert!(completion.is_complete());
    assert_eq!(fixed.selected_item(100.), 0);

    let again = fixed.animate_to_item(6, ms(1_000), Curves::LINEAR);
    painted_wheel_rows(&mut runtime, t + ms(1_032));
    painted_wheel_rows(&mut runtime, t + ms(1_532));
    assert_eq!(fixed.controller().offset(), 300.);
    assert!(!again.is_complete());
    painted_wheel_rows(&mut runtime, t + ms(2_032));
    assert_eq!(fixed.controller().offset(), 600.);
    assert!(again.is_complete());

    drop(runtime);
    assert!(
        fixed
            .animate_to_item(3, ms(1_000), Curves::LINEAR)
            .is_complete()
    );
}

#[test]
fn a_wheel_can_layout_inside_a_zero_size_animated_container() {
    use incular_widgets::{Align, Alignment, AnimatedContainer};

    let controller = FixedExtentScrollController::default();
    let rows = (0..20).map(|_| Widget::from(SizedBox::new())).collect();
    let wheel = ListWheelScrollView::new(
        controller.controller(),
        20.,
        WheelChildDelegate::children(rows),
    );
    let container = AnimatedContainer::new(Duration::ZERO)
        .width(0.)
        .height(0.)
        .child(wrap(wheel));
    let mut runtime = Runtime::new(Align::new(Alignment::CENTER, container).into()).unwrap();
    runtime
        .run_frame_at(Constraints::tight(SIZE), Instant::now())
        .unwrap();
    let tree = runtime.tree();
    let wheel = tree.element_with_key(&WHEEL).unwrap();
    let render = tree.render_id(wheel).unwrap();
    assert_eq!(tree.element_bounds(wheel).unwrap().size, Size::ZERO);
    assert_eq!(tree.render_size(render), Some(Size::ZERO));
    assert_eq!(controller.controller().viewport_extent(), 0.);
}

#[test]
fn wheel_lays_out_but_never_paints_or_taps_back_facing_rows() {
    use incular_core::{PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase};
    use incular_rendering::DisplayList;
    use incular_widgets::{
        Align, Alignment, CustomPaint, CustomPainter, GestureDetector, RawPointerEvent,
    };
    use std::{cell::RefCell, rc::Rc};

    struct TracePaint(u8, Rc<RefCell<Vec<u8>>>);

    impl CustomPainter for TracePaint {
        fn paint(&self, _: Size) -> DisplayList {
            self.1.borrow_mut().push(self.0);
            DisplayList::default()
        }

        fn should_repaint(&self, _: &Self) -> bool {
            true
        }
    }

    let fixed = FixedExtentScrollController::default();
    let paint_trace = Rc::new(RefCell::new(Vec::new()));
    let taps = Rc::new(RefCell::new(Vec::new()));
    let key = |index| Key::Value(98_000 + u64::from(index));
    let scene = |squeeze| {
        let rows = (0..100u8)
            .map(|index| {
                let tapped = taps.clone();
                let child =
                    ColoredBox::new(Color::rgba(index, 83, 217, 255), SizedBox::square(55.));
                let paint =
                    CustomPaint::from_painter(Size::ZERO, TracePaint(index, paint_trace.clone()))
                        .child(child);
                Widget::from(GestureDetector::new(paint).on_tap(move || {
                    tapped.borrow_mut().push(index);
                }))
                .with_key(key(index))
            })
            .collect();
        let mut wheel =
            ListWheelScrollView::new(fixed.controller(), 55., WheelChildDelegate::children(rows));
        wheel.viewport_mut().set_projection(WheelProjection {
            diameter_ratio: 0.9,
            squeeze,
            ..WheelProjection::default()
        });
        Align::new(Alignment::CENTER, SizedBox::new().height(120.).child(wheel)).into()
    };
    let mut runtime = Runtime::new(scene(1.45)).unwrap();
    let start = Instant::now();
    let position = |runtime: &Runtime, index| {
        let tree = runtime.tree();
        let element = tree.element_with_key(&key(index)).unwrap();
        let bounds = tree.element_bounds(element).unwrap();
        bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.)
    };
    let tap = |runtime: &mut Runtime, point, at: u64| {
        for (step, phase, buttons) in [
            (0, PointerPhase::Down, PRIMARY_POINTER_BUTTON),
            (1, PointerPhase::Up, 0),
        ] {
            let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                buttons,
                point,
                phase,
                start + Duration::from_millis(at + step),
            ));
        }
    };

    assert_eq!(painted_wheel_rows(&mut runtime, start), [0, 1]);
    assert_eq!(*paint_trace.borrow(), [0, 1]);
    assert_eq!(position(&runtime, 2).y, 410.);
    tap(&mut runtime, Offset::new(400., 300.), 1);
    assert_eq!(*taps.borrow(), [0]);
    tap(&mut runtime, Offset::new(400., 342.137), 5);
    assert_eq!(*taps.borrow(), [0, 1]);
    tap(&mut runtime, Offset::new(400., 410.), 9);
    assert_eq!(*taps.borrow(), [0, 1]);

    // A tighter squeeze keeps row 1 mounted and within the box's physical
    // bounds, but rotates its face away. This tap must not reach it.
    let root = runtime.tree().root().unwrap();
    let row = runtime.tree().element_with_key(&key(1)).unwrap();
    runtime.schedule_update(root, scene(0.75)).unwrap();
    assert_eq!(
        painted_wheel_rows(&mut runtime, start + Duration::from_millis(16)),
        [0]
    );
    assert_eq!(runtime.tree().element_with_key(&key(1)), Some(row));
    assert_eq!(position(&runtime, 1).y, 355.);
    tap(&mut runtime, Offset::new(400., 355.), 17);
    assert_eq!(*taps.borrow(), [0, 1]);

    // The same retained row re-enters the picture and gets its hit path back.
    runtime.schedule_update(root, scene(1.45)).unwrap();
    assert_eq!(
        painted_wheel_rows(&mut runtime, start + Duration::from_millis(32)),
        [0, 1]
    );
    assert_eq!(runtime.tree().element_with_key(&key(1)), Some(row));
    tap(&mut runtime, Offset::new(400., 342.137), 33);
    assert_eq!(*taps.borrow(), [0, 1, 1]);
}

#[test]
fn a_leftward_touch_drag_turns_the_horizontal_page_inside_a_vertical_wheel() {
    use incular_core::{PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase};
    use incular_widgets::{PageController, PageView, RawPointerEvent, Text};

    let page = PageController::default();
    let wheel = FixedExtentScrollController::default();
    let pages =
        PageView::new((0..100).map(|index| Text::new(index.to_string()))).controller(page.clone());
    let view = ListWheelScrollView::new(
        wheel.controller(),
        100.,
        WheelChildDelegate::children(vec![pages.into()]),
    );
    let mut runtime = Runtime::new(wrap(view)).unwrap();
    let start = Instant::now();
    let frame = |runtime: &mut Runtime, millis| {
        runtime
            .run_frame_at(
                Constraints::tight(SIZE),
                start + Duration::from_millis(millis),
            )
            .unwrap();
    };
    frame(&mut runtime, 0);
    assert_eq!(page.page(), Some(0.));
    for (millis, phase, x, buttons) in [
        (1, PointerPhase::Down, 400., PRIMARY_POINTER_BUTTON),
        (2, PointerPhase::Move, 380., PRIMARY_POINTER_BUTTON),
        (3, PointerPhase::Move, -400., PRIMARY_POINTER_BUTTON),
        (4, PointerPhase::Up, -400., 0),
    ] {
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            buttons,
            Offset::new(x, 300.),
            phase,
            start + Duration::from_millis(millis),
        ));
    }
    for millis in (16..2_000).step_by(16) {
        frame(&mut runtime, millis);
    }
    assert_eq!(page.page(), Some(1.));
    assert_eq!(wheel.controller().offset(), 0.);
}

#[test]
fn mounted_wheel_taps_the_rows_at_flutter_projected_centers() {
    use incular_core::{PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase};
    use incular_widgets::{GestureDetector, RawPointerEvent};
    use std::{cell::RefCell, rc::Rc};

    for off_axis in [0., 0.15] {
        let fixed = FixedExtentScrollController::with_item_extent(10, 100.);
        let taps = Rc::new(RefCell::new(Vec::new()));
        let rows = (0..100u8)
            .map(|index| {
                let tapped = taps.clone();
                let child =
                    ColoredBox::new(Color::rgba(index, 83, 217, 255), SizedBox::square(100.));
                Widget::from(GestureDetector::new(child).on_tap(move || {
                    tapped.borrow_mut().push(index);
                }))
            })
            .collect();
        let mut wheel =
            ListWheelScrollView::new(fixed.controller(), 100., WheelChildDelegate::children(rows));
        wheel
            .viewport_mut()
            .set_projection(WheelProjection::new(2., 0.003, off_axis, 1.));
        let mut runtime = Runtime::new(wrap(wheel)).unwrap();
        let start = Instant::now();
        assert_eq!(
            painted_wheel_rows(&mut runtime, start),
            [7, 8, 9, 10, 11, 12, 13]
        );

        // Viewport-local coordinates measured on Flutter's painted render boxes;
        // tapping native flat layout bounds would conceal the projection error.
        for (step, point) in [
            Offset::new(376.6842, 58.28952),
            Offset::new(388.24918, 114.88297),
            Offset::new(396.80582, 198.58441),
            Offset::new(400., 300.),
            Offset::new(396.80582, 401.4156),
            Offset::new(388.24918, 485.11703),
            Offset::new(376.6842, 541.7105),
        ]
        .into_iter()
        .enumerate()
        {
            let point = if off_axis == 0. {
                Offset::new(400., point.y)
            } else {
                point
            };
            for (millis, phase, buttons) in [
                (1, PointerPhase::Down, PRIMARY_POINTER_BUTTON),
                (2, PointerPhase::Up, 0),
            ] {
                let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
                    1,
                    0,
                    PointerDeviceKind::Touch,
                    buttons,
                    point,
                    phase,
                    start + Duration::from_millis(10 * step as u64 + millis),
                ));
            }
        }
        assert_eq!(*taps.borrow(), [7, 8, 9, 10, 11, 12, 13]);
    }
}

#[test]
fn mounted_middle_row_emits_the_full_default_flutter_paint_transform() {
    let controller = incular_scroll::ScrollController::new();
    let child = ColoredBox::new(Color::WHITE, SizedBox::new().width(200.).height(100.));
    let wheel = ListWheelScrollView::new(
        controller,
        100.,
        WheelChildDelegate::children(vec![Widget::from(child)]),
    );
    let mut runtime = Runtime::new(wrap(wheel)).unwrap();
    let frame = runtime
        .run_frame_at(Constraints::tight(SIZE), Instant::now())
        .unwrap()
        .0;
    let frame = frame.expanded();
    let (matrix, bounds, projected) = frame
        .commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::PushProjectiveTransform {
                matrix,
                bounds,
                projected_bounds,
                ..
            } => Some((matrix, *bounds, *projected_bounds)),
            _ => None,
        })
        .expect("the mounted middle row must emit its Flutter paint transform");
    let expected = [
        1., 0., 0., 0., 0., 1., 0., 0., -1.2, -0.9, 1., -0.003, 0., 0., 0., 1.,
    ];
    for (index, (actual, expected)) in matrix.columns().iter().zip(expected).enumerate() {
        assert!((actual - expected).abs() <= 0.000001, "matrix slot {index}");
    }
    assert_eq!(
        bounds,
        Rect::from_origin_size(Offset::new(300., 250.), Size::new(200., 100.))
    );
    assert_eq!(projected, bounds);
}

#[test]
fn dimmed_wheel_retains_one_opacity_pass_even_for_empty_rows() {
    let fixed = FixedExtentScrollController::default();
    let scene = |alpha| {
        let mut wheel = ListWheelScrollView::new(
            fixed.controller(),
            20.,
            WheelChildDelegate::children((0..20).map(|_| SizedBox::expand().into()).collect()),
        );
        wheel.viewport_mut().set_over_under_center_opacity(alpha);
        wrap(wheel)
    };
    let mut runtime = Runtime::new(scene(0.5)).unwrap();
    let t = Instant::now();
    let passes = |runtime: &mut Runtime, millis| {
        let frame = runtime
            .run_frame_at(Constraints::tight(SIZE), t + Duration::from_millis(millis))
            .unwrap()
            .0;
        frame
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushOpacity { layer, alpha, .. } => Some((*layer, *alpha)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let original = passes(&mut runtime, 0);
    assert_eq!(original.len(), 1);
    let group = original[0].0;
    assert_eq!(original[0].1, 128. / 255.);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(0.75)).unwrap();
    assert_eq!(passes(&mut runtime, 16), [(group, 191. / 255.)]);
    runtime.schedule_update(root, scene(1.)).unwrap();
    assert!(passes(&mut runtime, 32).is_empty());
}
