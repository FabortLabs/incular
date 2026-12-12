//! Retained keyboard scroll actions from Flutter 3.50 scrollable_helpers_test.dart.

use std::time::Duration;

use incular_config::{Axis, Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{
    Code, KeyboardEvent, KeyboardKey, Modifiers, NamedKey, Offset, Rect, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_scroll::ScrollPhysics;
use incular_widgets::{
    CustomScrollView, Directionality, Focus, SizedBox, Sliver, SliverToBoxAdapter, Widget,
    internal::{Key, ScrollController},
};

fn keyboard_key(runtime: &mut Runtime, code: Code, name: NamedKey, modifiers: Modifiers) {
    let key = KeyboardKey::Named(name);
    let mut down = KeyboardEvent::key_down(key.clone(), code);
    let mut up = KeyboardEvent::key_up(key, code);
    down.modifiers = modifiers;
    up.modifiers = modifiers;
    let _ = runtime.dispatch_keyboard_event(down);
    let _ = runtime.dispatch_keyboard_event(up);
}

fn press_and_settle(
    runtime: &mut Runtime,
    view: Constraints,
    now: &mut Instant,
    code: Code,
    name: NamedKey,
    modifiers: Modifiers,
) {
    if modifiers.ctrl() {
        let mut ctrl =
            KeyboardEvent::key_down(KeyboardKey::Named(NamedKey::Control), Code::ControlLeft);
        ctrl.modifiers = Modifiers::CONTROL;
        let _ = runtime.dispatch_keyboard_event(ctrl);
    }
    keyboard_key(runtime, code, name, modifiers);
    if modifiers.ctrl() {
        let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_up(
            KeyboardKey::Named(NamedKey::Control),
            Code::ControlLeft,
        ));
    }
    for _ in 0..10 {
        *now += Duration::from_millis(16);
        runtime.run_frame_at(view, *now).unwrap();
    }
}

fn compare(
    axis: Axis,
    ambient: TextDirection,
    environment: TextDirection,
    reverse: bool,
    physics: Option<ScrollPhysics>,
    first_rect: Rect,
    steps: &[(Code, NamedKey, Modifiers, f32, Rect)],
) {
    let controller = ScrollController::new();
    let key = Key::from("Box 0");
    let rows = (0..20)
        .map(|index| {
            let mut box_ = SizedBox::new();
            if axis == Axis::Horizontal {
                box_ = box_.width(50.);
            } else {
                box_ = box_.height(50.);
            }
            let child = Widget::from(box_).with_key(Key::from(format!("Box {index}").as_str()));
            Box::new(SliverToBoxAdapter::new(
                Focus::new(child).autofocus(index == 0),
            )) as Box<dyn Sliver>
        })
        .collect::<Vec<_>>();
    let scroll = CustomScrollView::new(rows)
        .controller(controller.clone())
        .scroll_direction(axis)
        .reverse(reverse);
    let scroll = match physics {
        None => scroll,
        Some(physics) => scroll.physics(physics),
    };
    let root = Directionality::new(ambient, scroll);
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.set_environment(RuntimeEnvironment {
        text_direction: environment,
        ..Default::default()
    });
    let view = Constraints::tight(Size::new(800., 600.));
    let mut now = Instant::now();
    runtime.run_frame_at(view, now).unwrap();
    now += Duration::from_millis(16);
    runtime.run_frame_at(view, now).unwrap();
    assert!(runtime.focused_element().is_some());
    let child = runtime.tree().element_with_key(&key).unwrap();
    assert_eq!(controller.offset(), 0.);
    assert_eq!(runtime.tree().element_bounds(child).unwrap(), first_rect);
    for &(code, name, modifiers, offset, bounds) in steps {
        press_and_settle(&mut runtime, view, &mut now, code, name, modifiers);
        assert_eq!(
            controller.offset(),
            offset,
            "{ambient:?} {environment:?} {code:?}"
        );
        assert_eq!(
            runtime.tree().element_bounds(child).unwrap(),
            bounds,
            "{ambient:?} {environment:?} {code:?}"
        );
    }
    if physics == Some(ScrollPhysics::NEVER_SCROLLABLE) {
        assert!(controller.jump_to(80.));
        runtime
            .run_frame_at(view, now + Duration::from_millis(16))
            .unwrap();
        assert_eq!(controller.offset(), 80.);
        assert_eq!(runtime.tree().element_bounds(child).unwrap(), v(-80.));
    }
}

fn h(x: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, 0.), Size::new(50., 600.))
}

#[test]
fn horizontal_ltr_keyboard_uses_its_physical_axis() {
    for environment in [TextDirection::Ltr, TextDirection::Rtl] {
        compare(
            Axis::Horizontal,
            TextDirection::Ltr,
            environment,
            false,
            None,
            h(0.),
            &[
                (
                    Code::ArrowRight,
                    NamedKey::ArrowRight,
                    Modifiers::CONTROL,
                    50.,
                    h(-50.),
                ),
                (
                    Code::ArrowLeft,
                    NamedKey::ArrowLeft,
                    Modifiers::CONTROL,
                    0.,
                    h(0.),
                ),
            ],
        );
    }
}

#[test]
fn horizontal_rtl_keyboard_uses_its_physical_axis() {
    for environment in [TextDirection::Ltr, TextDirection::Rtl] {
        compare(
            Axis::Horizontal,
            TextDirection::Rtl,
            environment,
            false,
            None,
            h(750.),
            &[
                (
                    Code::ArrowLeft,
                    NamedKey::ArrowLeft,
                    Modifiers::CONTROL,
                    50.,
                    h(800.),
                ),
                (
                    Code::ArrowRight,
                    NamedKey::ArrowRight,
                    Modifiers::CONTROL,
                    0.,
                    h(750.),
                ),
            ],
        );
    }
}

fn v(y: f32) -> Rect {
    Rect::from_origin_size(Offset::new(0., y), Size::new(800., 50.))
}

#[test]
fn reversed_vertical_keyboard_scrolls_by_a_line_and_a_clamped_page() {
    for direction in [TextDirection::Ltr, TextDirection::Rtl] {
        compare(
            Axis::Vertical,
            direction,
            direction,
            true,
            None,
            v(550.),
            &[
                (
                    Code::ArrowUp,
                    NamedKey::ArrowUp,
                    Modifiers::CONTROL,
                    50.,
                    v(600.),
                ),
                (
                    Code::ArrowDown,
                    NamedKey::ArrowDown,
                    Modifiers::CONTROL,
                    0.,
                    v(550.),
                ),
                (
                    Code::PageUp,
                    NamedKey::PageUp,
                    Modifiers::empty(),
                    400.,
                    v(950.),
                ),
                (
                    Code::PageDown,
                    NamedKey::PageDown,
                    Modifiers::empty(),
                    0.,
                    v(550.),
                ),
            ],
        );
    }
}

#[test]
fn explicit_reverse_flips_the_resolved_horizontal_keyboard_direction() {
    compare(
        Axis::Horizontal,
        TextDirection::Ltr,
        TextDirection::Rtl,
        true,
        None,
        h(750.),
        &[
            (
                Code::ArrowLeft,
                NamedKey::ArrowLeft,
                Modifiers::CONTROL,
                50.,
                h(800.),
            ),
            (
                Code::ArrowRight,
                NamedKey::ArrowRight,
                Modifiers::CONTROL,
                0.,
                h(750.),
            ),
        ],
    );
    compare(
        Axis::Horizontal,
        TextDirection::Rtl,
        TextDirection::Rtl,
        true,
        None,
        h(0.),
        &[
            (
                Code::ArrowRight,
                NamedKey::ArrowRight,
                Modifiers::CONTROL,
                50.,
                h(-50.),
            ),
            (
                Code::ArrowLeft,
                NamedKey::ArrowLeft,
                Modifiers::CONTROL,
                0.,
                h(0.),
            ),
        ],
    );
}

#[test]
fn never_scrollable_ignores_keyboard_line_and_page_but_default_scrolls() {
    let steps = [
        (
            Code::ArrowDown,
            NamedKey::ArrowDown,
            Modifiers::CONTROL,
            50.,
            v(-50.),
        ),
        (
            Code::ArrowUp,
            NamedKey::ArrowUp,
            Modifiers::CONTROL,
            0.,
            v(0.),
        ),
        (
            Code::PageDown,
            NamedKey::PageDown,
            Modifiers::empty(),
            400.,
            v(-400.),
        ),
        (
            Code::PageUp,
            NamedKey::PageUp,
            Modifiers::empty(),
            0.,
            v(0.),
        ),
    ];
    compare(
        Axis::Vertical,
        TextDirection::Ltr,
        TextDirection::Ltr,
        false,
        None,
        v(0.),
        &steps,
    );
    compare(
        Axis::Vertical,
        TextDirection::Ltr,
        TextDirection::Ltr,
        false,
        Some(ScrollPhysics::NEVER_SCROLLABLE),
        v(0.),
        &steps.map(|(code, key, modifiers, _, _)| (code, key, modifiers, 0., v(0.))),
    );
}

#[test]
fn keyboard_crosses_center_with_signed_offsets_and_clamps_at_the_end() {
    let controller = ScrollController::new();
    let slivers = (0..20).map(|i| {
        let child = Widget::from(SizedBox::new().height(100.)).with_key(Key::from(i as u64));
        Box::new(SliverToBoxAdapter::new(
            Focus::new(child).autofocus(i == 10),
        )) as Box<dyn Sliver>
    });
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            CustomScrollView::new(slivers)
                .center(10)
                .controller(controller.clone()),
        )
        .into(),
    )
    .unwrap();
    let view = Constraints::tight(Size::new(800., 600.));
    let mut time = Instant::now();
    runtime.run_frame_at(view, time).unwrap();
    time += Duration::from_millis(16);
    runtime.run_frame_at(view, time).unwrap();
    assert!(runtime.focused_element().is_some());
    let centered = runtime.tree().element_with_key(&Key::from(10_u64)).unwrap();
    let check = |runtime: &Runtime, offset: f32| {
        assert_eq!(controller.offset(), offset);
        assert_eq!(
            runtime.tree().element_bounds(centered).unwrap(),
            Rect::from_origin_size(Offset::new(0., -offset), Size::new(800., 100.))
        );
    };
    check(&runtime, 0.);
    for (code, key, target) in [
        (Code::ArrowDown, NamedKey::ArrowDown, 400.),
        (Code::ArrowUp, NamedKey::ArrowUp, -100.),
    ] {
        for _ in 0..10 {
            press_and_settle(&mut runtime, view, &mut time, code, key, Modifiers::CONTROL);
        }
        check(&runtime, target);
    }
}

fn compare_primary_actions(allow_fallback: bool) {
    use incular_widgets::{PrimaryScrollController, Scrollable, Viewport};

    let controller = ScrollController::new();
    let outer_focus = Key::from("outside the viewport");
    let first = Key::from("Box 0");
    let viewport = Scrollable::new(|offset| {
        Viewport::new((0..20).map(|index| {
            let row = Widget::from(SizedBox::new().height(50.))
                .with_key(Key::from(format!("Box {index}").as_str()));
            Box::new(SliverToBoxAdapter::new(row)) as Box<dyn Sliver>
        }))
        .controller(offset.clone())
    })
    .controller(controller.clone());
    let viewport = if allow_fallback {
        viewport
    } else {
        viewport.allow_primary_scroll_actions(false)
    };
    let mut runtime = Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            PrimaryScrollController::new(
                controller.clone(),
                Widget::from(Focus::new(viewport).autofocus(true)).with_key(outer_focus.clone()),
            ),
        )
        .into(),
    )
    .unwrap();
    let view = Constraints::tight(Size::new(800., 600.));
    let mut now = Instant::now();
    runtime.run_frame_at(view, now).unwrap();
    now += Duration::from_millis(16);
    runtime.run_frame_at(view, now).unwrap();
    assert_eq!(
        runtime.focused_element(),
        runtime.tree().element_with_key(&outer_focus)
    );
    let child = runtime.tree().element_with_key(&first).unwrap();
    assert_eq!(controller.offset(), 0.);
    assert_eq!(runtime.tree().element_bounds(child).unwrap(), v(0.));

    for (code, name, modifiers, want_offset) in [
        (
            Code::ArrowDown,
            NamedKey::ArrowDown,
            Modifiers::CONTROL,
            50.,
        ),
        (Code::ArrowUp, NamedKey::ArrowUp, Modifiers::CONTROL, 0.),
        (Code::PageDown, NamedKey::PageDown, Modifiers::empty(), 400.),
        (Code::PageUp, NamedKey::PageUp, Modifiers::empty(), 0.),
    ] {
        press_and_settle(&mut runtime, view, &mut now, code, name, modifiers);
        let expected = if allow_fallback { want_offset } else { 0. };
        assert_eq!(controller.offset(), expected, "{code:?}");
        assert_eq!(
            runtime.tree().element_bounds(child).unwrap(),
            v(-expected),
            "{code:?}"
        );
    }

    let command = incular_widgets::ScrollIntent::new(incular_config::AxisDirection::Down);
    assert_eq!(
        runtime.invoke_action_at(child, &incular_widgets::Intent::from(command)),
        Some(incular_widgets::ActionResult::Handled)
    );
    for _ in 0..10 {
        now += Duration::from_millis(16);
        runtime.run_frame_at(view, now).unwrap();
    }
    assert_eq!(controller.offset(), 50.);
    assert_eq!(runtime.tree().element_bounds(child).unwrap(), v(-50.));
}

#[test]
fn unavailable_primary_action_context_leaves_all_four_keys_stationary() {
    compare_primary_actions(false);
}

#[test]
fn the_default_primary_action_context_still_serves_focus_above_a_custom_viewport() {
    compare_primary_actions(true);
}

#[test]
fn the_inner_horizontal_grid_position_owns_a_focused_cells_scroll_action() {
    use incular_config::AxisDirection;
    use incular_widgets::{
        ActionResult, ChildVicinity, Column, FocusNode, Intent, ScrollIntent,
        SingleChildScrollView, TwoDimensionalChildDelegate, TwoDimensionalScrollView, WidgetsApp,
    };

    let outer = ScrollController::new();
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let cell = FocusNode::new();
    let outside = FocusNode::new();
    let cells = TwoDimensionalChildDelegate::new(20, 20, {
        let cell = cell.clone();
        move |index| {
            let box_ = SizedBox::new().width(100.).height(100.);
            Some(if index == ChildVicinity::new(0, 0) {
                Focus::new(box_).node(cell.clone()).into()
            } else {
                box_.into()
            })
        }
    });
    let grid = TwoDimensionalScrollView::with_controllers(
        cells,
        horizontal.clone(),
        vertical.clone(),
        100.,
        100.,
    );
    let page = SingleChildScrollView::new(Column::new([
        Widget::from(SizedBox::new().height(200.).child(grid)),
        Focus::new(SizedBox::new().height(100.))
            .node(outside.clone())
            .into(),
        SizedBox::new().height(1000.).into(),
    ]))
    .controller(outer.clone());
    let mut runtime = Runtime::new(WidgetsApp::new(page).into()).unwrap();
    let view = Constraints::tight(Size::new(800., 600.));
    let mut now = Instant::now();
    runtime.run_frame_at(view, now).unwrap();
    cell.request_focus();
    now += Duration::from_millis(16);
    runtime.run_frame_at(view, now).unwrap();
    let focused = runtime.focused_element().unwrap();
    assert!(cell.has_primary_focus());
    let right = Intent::from(ScrollIntent::new(AxisDirection::Right));
    assert_eq!(
        runtime.invoke_action_at(focused, &right),
        Some(ActionResult::Handled)
    );
    for _ in 0..10 {
        now += Duration::from_millis(16);
        runtime.run_frame_at(view, now).unwrap();
    }
    assert_eq!(
        (horizontal.offset(), vertical.offset(), outer.offset()),
        (50., 0., 0.)
    );
    press_and_settle(
        &mut runtime,
        view,
        &mut now,
        Code::PageDown,
        NamedKey::PageDown,
        Modifiers::empty(),
    );
    assert_eq!(
        (horizontal.offset(), vertical.offset(), outer.offset()),
        (50., 0., 0.)
    );
    assert!(cell.has_primary_focus());
    outside.request_focus();
    now += Duration::from_millis(16);
    runtime.run_frame_at(view, now).unwrap();
    press_and_settle(
        &mut runtime,
        view,
        &mut now,
        Code::PageDown,
        NamedKey::PageDown,
        Modifiers::empty(),
    );
    assert_eq!(
        (horizontal.offset(), vertical.offset(), outer.offset()),
        (50., 0., 480.)
    );
}

#[test]
fn a_grid_calculator_reads_current_position_metrics_and_rebinds_without_losing_focus() {
    use std::{cell::RefCell, rc::Rc};

    use incular_config::AxisDirection;
    use incular_widgets::{
        ActionResult, ChildVicinity, FocusNode, Intent, ScrollIncrementType, ScrollIntent,
        TwoDimensionalChildDelegate, TwoDimensionalScrollView,
    };

    let calls = Rc::new(RefCell::new(Vec::new()));
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let cell = FocusNode::new();
    let cells = TwoDimensionalChildDelegate::new(20, 20, {
        let cell = cell.clone();
        move |index| {
            let box_ = SizedBox::new().width(100.).height(100.);
            Some(if index == ChildVicinity::new(0, 0) {
                Focus::new(box_).node(cell.clone()).into()
            } else {
                box_.into()
            })
        }
    });
    let build = |increment| {
        let grid = TwoDimensionalScrollView::with_controllers(
            cells.clone(),
            horizontal.clone(),
            vertical.clone(),
            100.,
            100.,
        );
        let grid = if let Some(increment) = increment {
            let calls = calls.clone();
            grid.increment_calculator(move |details| {
                calls.borrow_mut().push((
                    details.increment_type,
                    details.metrics.axis_direction,
                    details.metrics.pixels,
                    details.metrics.viewport_dimension,
                ));
                increment
            })
        } else {
            grid
        };
        Widget::from(grid)
    };
    let mut runtime = Runtime::new(build(Some(37.5))).unwrap();
    let view = Constraints::tight(Size::new(800., 600.));
    let mut now = Instant::now();
    runtime.run_frame_at(view, now).unwrap();
    cell.request_focus();
    now += Duration::from_millis(16);
    runtime.run_frame_at(view, now).unwrap();
    let focused = runtime.focused_element().unwrap();
    let root = runtime.tree().root().unwrap();
    let right = Intent::from(ScrollIntent::new(AxisDirection::Right));
    let down = Intent::from(
        ScrollIntent::new(AxisDirection::Down).increment_type(ScrollIncrementType::Page),
    );
    let scroll_line = |runtime: &mut Runtime, now: &mut Instant| {
        assert_eq!(
            runtime.invoke_action_at(focused, &right),
            Some(ActionResult::Handled)
        );
        for _ in 0..10 {
            *now += Duration::from_millis(16);
            runtime.run_frame_at(view, *now).unwrap();
        }
        assert_eq!(runtime.focused_element(), Some(focused));
    };
    scroll_line(&mut runtime, &mut now);
    assert_eq!(horizontal.offset(), 37.5);
    assert_eq!(
        runtime.invoke_action_at(focused, &down),
        Some(ActionResult::Handled)
    );
    assert_eq!(
        &*calls.borrow(),
        &[(ScrollIncrementType::Line, AxisDirection::Right, 0., 800.)]
    );
    assert_eq!(vertical.offset(), 0.);

    runtime.schedule_update(root, build(Some(0.))).unwrap();
    now += Duration::from_millis(16);
    runtime.run_frame_at(view, now).unwrap();
    scroll_line(&mut runtime, &mut now);
    assert_eq!(horizontal.offset(), 37.5);
    assert_eq!(
        calls.borrow().last(),
        Some(&(ScrollIncrementType::Line, AxisDirection::Right, 37.5, 800.))
    );

    runtime.schedule_update(root, build(None)).unwrap();
    now += Duration::from_millis(16);
    runtime.run_frame_at(view, now).unwrap();
    scroll_line(&mut runtime, &mut now);
    assert_eq!(horizontal.offset(), 87.5);
    assert_eq!(calls.borrow().len(), 2);
    assert!(cell.has_primary_focus());
}
