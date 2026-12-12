//! Real touch hits during and after a two-dimensional scroll activity.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Axis, Constraints, TargetPlatform, TextDirection};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    ChildVicinity, DiagonalDragBehavior, Directionality, GestureDetector, RawPointerEvent,
    SizedBox, Text, TwoDimensionalChildDelegate, TwoDimensionalScrollView, Widget,
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};
const CELL: f32 = 200.;

struct Contact {
    runtime: Runtime,
    start: Instant,
    last_time: u64,
    pointer: u64,
}

impl Contact {
    fn frame(&mut self, advance: u64) {
        self.last_time += advance;
        self.runtime
            .run_frame_at(
                Constraints::tight(WINDOW),
                self.start + Duration::from_millis(self.last_time),
            )
            .unwrap();
    }

    fn touch(&mut self, phase: PointerPhase, point: Offset, advance: u64) {
        self.last_time += advance;
        self.runtime.handle_raw_pointer_event(RawPointerEvent::new(
            self.pointer,
            self.pointer,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            point,
            phase,
            self.start + Duration::from_millis(self.last_time),
        ));
    }

    fn tap(&mut self, point: Offset) {
        self.pointer += 1;
        self.touch(PointerPhase::Down, point, 1);
        self.touch(PointerPhase::Up, point, 1);
        self.frame(50);
    }

    fn fling(&mut self, horizontal: bool) {
        self.pointer += 1;
        let start = Offset::new(400., 300.);
        let point = |step: u32| {
            let delta = 4. * step as f32;
            start
                - if horizontal {
                    Offset::new(delta, 0.)
                } else {
                    Offset::new(0., delta)
                }
        };
        self.touch(PointerPhase::Down, start, 1);
        for step in 1..=50 {
            self.touch(PointerPhase::Move, point(step), 2);
            if step % 8 == 0 {
                self.frame(0);
            }
        }
        self.touch(PointerPhase::Up, point(50), 2);
        self.frame(0);
        self.frame(50);
    }
}

#[test]
fn a_tap_stops_either_axis_without_tapping_its_child_then_the_next_tap_is_delivered() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        for horizontal in [false, true] {
            check_fling_cancellation(platform, horizontal);
        }
    }
}

fn check_fling_cancellation(platform: TargetPlatform, horizontal: bool) {
    let tapped = Rc::new(RefCell::new(Vec::new()));
    let delegate = TwoDimensionalChildDelegate::new(101, 101, {
        let tapped = tapped.clone();
        move |cell| {
            let tapped = tapped.clone();
            Some(Widget::from(
                GestureDetector::new(
                    SizedBox::new()
                        .width(CELL)
                        .height(CELL)
                        .child(Text::new(format!("{cell:?}"))),
                )
                .on_tap_up(move |_| tapped.borrow_mut().push(cell)),
            ))
        }
    });
    let mut view = TwoDimensionalScrollView::new(delegate, CELL, CELL);
    view.scrollable_mut()
        .set_diagonal_drag_behavior(DiagonalDragBehavior::Free);
    let x = view.scrollable().horizontal_controller();
    let y = view.scrollable().vertical_controller();
    let (moved, other) = if horizontal { (&x, &y) } else { (&y, &x) };
    let root = Directionality::new(TextDirection::Ltr, view);
    let runtime = Runtime::new(Widget::environment_scope(platform, root.into())).unwrap();
    let mut contact = Contact {
        runtime,
        start: Instant::now(),
        last_time: 0,
        pointer: 0,
    };
    contact.frame(0);
    assert_eq!((x.offset(), y.offset()), (0., 0.));
    assert_eq!((x.activity_velocity(), y.activity_velocity()), (0., 0.));
    let tap_point = Offset::new(90., 90.);
    contact.tap(tap_point);
    assert_eq!(*tapped.borrow(), [ChildVicinity::new(0, 0)]);

    contact.fling(horizontal);
    assert_eq!(*tapped.borrow(), [ChildVicinity::new(0, 0)]);
    let stopped = moved.offset();
    assert!(
        stopped > 170.,
        "{platform:?}, horizontal {horizontal}: {stopped}"
    );
    assert!(
        moved.activity_velocity() > 1500.,
        "{platform:?}, horizontal {horizontal}: {}",
        moved.activity_velocity()
    );
    assert_eq!((other.offset(), other.activity_velocity()), (0., 0.));

    contact.tap(tap_point);
    assert_eq!(*tapped.borrow(), [ChildVicinity::new(0, 0)]);
    assert_eq!((moved.offset(), moved.activity_velocity()), (stopped, 0.));
    assert_eq!((other.offset(), other.activity_velocity()), (0., 0.));

    contact.tap(tap_point);
    let expected = ChildVicinity::new(
        ((tap_point.x + x.offset()) / CELL).floor() as usize,
        ((tap_point.y + y.offset()) / CELL).floor() as usize,
    );
    assert_eq!(*tapped.borrow(), [ChildVicinity::new(0, 0), expected]);
    assert_eq!((moved.offset(), moved.activity_velocity()), (stopped, 0.));
    assert_eq!((other.offset(), other.activity_velocity()), (0., 0.));
}

#[test]
fn configured_down_includes_the_first_physical_drag_delta_on_each_axis() {
    use incular_core::DragStartBehavior;

    for horizontal in [false, true] {
        for (behavior, expected) in [
            (DragStartBehavior::Start, 0.),
            (DragStartBehavior::Down, 60.),
        ] {
            let delegate = TwoDimensionalChildDelegate::new(30, 30, |_| {
                Some(SizedBox::new().width(CELL).height(CELL).into())
            });
            let view =
                TwoDimensionalScrollView::new(delegate, CELL, CELL).drag_start_behavior(behavior);
            let x = view.scrollable().horizontal_controller();
            let y = view.scrollable().vertical_controller();
            let (moved, other) = if horizontal { (&x, &y) } else { (&y, &x) };
            let runtime =
                Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
            let mut contact = Contact {
                runtime,
                start: Instant::now(),
                last_time: 0,
                pointer: 1,
            };
            contact.frame(0);
            let first = Offset::new(400., 300.);
            let next = first
                - if horizontal {
                    Offset::new(60., 0.)
                } else {
                    Offset::new(0., 60.)
                };
            contact.touch(PointerPhase::Down, first, 1);
            contact.touch(PointerPhase::Move, next, 20);
            assert_eq!(
                moved.offset(),
                expected,
                "{behavior:?}, horizontal={horizontal}"
            );
            assert_eq!(other.offset(), 0.);
            contact.touch(PointerPhase::Cancel, next, 1);
        }
    }
}

#[test]
fn an_axis_without_scroll_range_does_not_block_the_other_axis() {
    for horizontal_has_content in [false, true] {
        for mode in [
            DiagonalDragBehavior::Free,
            DiagonalDragBehavior::WeightedEvent,
            DiagonalDragBehavior::WeightedContinuous,
        ] {
            let (rows, columns) = if horizontal_has_content {
                (2, 21)
            } else {
                (21, 2)
            };
            let delegate = TwoDimensionalChildDelegate::new(rows, columns, |cell| {
                Some(Widget::from(SizedBox::square(CELL).child(
                    incular_widgets::Center::new(Text::new(format!(
                        "C{}:R{}",
                        cell.x_index, cell.y_index
                    ))),
                )))
            });
            let mut view = TwoDimensionalScrollView::new(delegate, CELL, CELL);
            view.scrollable_mut().set_diagonal_drag_behavior(mode);
            let x = view.scrollable().horizontal_controller();
            let y = view.scrollable().vertical_controller();
            let native = Widget::environment_scope(
                TargetPlatform::Android,
                Directionality::new(TextDirection::Ltr, view).into(),
            );
            let mut contact = Contact {
                runtime: Runtime::new(native).unwrap(),
                start: Instant::now(),
                last_time: 0,
                pointer: 0,
            };
            contact.frame(0);
            let (active, inactive, extent) = if horizontal_has_content {
                (&x, &y, 3400.)
            } else {
                (&y, &x, 3600.)
            };
            assert_eq!((active.max_offset(), inactive.max_offset()), (extent, 0.));
            assert_eq!((x.offset(), y.offset()), (0., 0.));
            let settle = |contact: &mut Contact| {
                for _ in 0..250 {
                    if x.activity_velocity() == 0. && y.activity_velocity() == 0. {
                        return;
                    }
                    contact.frame(16);
                }
                panic!("fling never settled: {mode:?}, horizontal={horizontal_has_content}");
            };
            contact.fling(!horizontal_has_content);
            settle(&mut contact);
            assert_eq!((x.offset(), y.offset()), (0., 0.), "{mode:?}");
            contact.fling(horizontal_has_content);
            settle(&mut contact);
            assert_eq!(inactive.offset(), 0., "{mode:?}");
            assert!(
                active.offset() > 840.,
                "{mode:?} horizontal={horizontal_has_content}: {}",
                active.offset()
            );
        }
    }
}

#[test]
fn the_mounted_viewport_interprets_cache_extent_as_viewport_dimensions() {
    use incular_widgets::CacheExtentStyle;
    let mut view = TwoDimensionalScrollView::new(
        TwoDimensionalChildDelegate::new(6, 6, |_| Some(SizedBox::square(CELL).into())),
        CELL,
        CELL,
    );
    view.viewport_mut()
        .set_cache_extent(1., CacheExtentStyle::Viewport);
    let scene = Widget::from(view).with_key("cache-viewport");
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, scene).into()).unwrap();
    runtime.run_frame(Constraints::tight(WINDOW)).unwrap();
    let element = runtime
        .tree()
        .element_with_key(&"cache-viewport".into())
        .unwrap();
    let layout = runtime.tree().two_dimensional_layout(element).unwrap();
    assert_eq!(layout.size, WINDOW);
    assert_eq!(layout.cache_rect.size, Size::new(2400., 1800.));
    assert_eq!(layout.row_range, 0..6);
    assert_eq!(layout.column_range, 0..6);
    assert_eq!(layout.children.len(), 36);
    assert_eq!(
        layout.children.iter().filter(|child| child.visible).count(),
        12
    );
}

#[test]
fn a_tap_after_a_settled_fling_reaches_the_new_cell_without_moving_the_view() {
    let hits = Rc::new(RefCell::new(Vec::new()));
    let delegate = TwoDimensionalChildDelegate::new(101, 101, {
        let hits = hits.clone();
        move |cell| {
            let hits = hits.clone();
            Some(Widget::from(
                GestureDetector::new(SizedBox::square(CELL).child(Text::new(format!("{cell:?}"))))
                    .on_tap_up(move |_| hits.borrow_mut().push(cell)),
            ))
        }
    });
    let mut view = TwoDimensionalScrollView::new(delegate, CELL, CELL);
    view.scrollable_mut()
        .set_diagonal_drag_behavior(DiagonalDragBehavior::Free);
    let x = view.scrollable().horizontal_controller();
    let y = view.scrollable().vertical_controller();
    let root = Widget::environment_scope(
        TargetPlatform::Android,
        Directionality::new(TextDirection::Ltr, view).into(),
    );
    let mut contact = Contact {
        runtime: Runtime::new(root).unwrap(),
        start: Instant::now(),
        last_time: 0,
        pointer: 0,
    };
    contact.frame(0);
    assert!(hits.borrow().is_empty());
    assert_eq!((x.offset(), y.offset()), (0., 0.));
    let hit_point = Offset::new(90., 90.);
    contact.tap(hit_point);
    assert_eq!(*hits.borrow(), [ChildVicinity::new(0, 0)]);
    contact.fling(false);
    assert_eq!(*hits.borrow(), [ChildVicinity::new(0, 0)]);
    assert_eq!((x.offset(), x.activity_velocity()), (0., 0.));
    assert!(y.offset() > 170. && y.activity_velocity() > 1500.);
    for _ in 0..250 {
        if y.activity_velocity() == 0. {
            break;
        }
        contact.frame(16);
    }
    let settled = y.offset();
    assert!(settled > 800., "settled at {settled}");
    assert_eq!((x.activity_velocity(), y.activity_velocity()), (0., 0.));
    assert_eq!(*hits.borrow(), [ChildVicinity::new(0, 0)]);
    contact.tap(hit_point);
    assert_eq!(
        *hits.borrow(),
        [ChildVicinity::new(0, 0), ChildVicinity::new(0, 4)],
        "offset {settled} before tap"
    );
    assert_eq!((x.offset(), y.offset()), (0., settled));
    assert_eq!((x.activity_velocity(), y.activity_velocity()), (0., 0.));
}

#[test]
fn the_grid_dismisses_the_editor_only_on_a_drag_update_and_an_overlay_does_not_reopen_it() {
    use incular_config::EdgeInsets;
    use incular_platform::TextInputCommand;
    use incular_text::TextEditingController;
    use incular_widgets::{
        ColoredBox, Column, EditableText, Expanded, FocusNode, Positioned, ScrollBehavior,
        ScrollConfiguration, ScrollController, ScrollViewKeyboardDismissBehavior as Dismiss, Stack,
    };
    for (explicit, ambient, dismissed) in [
        (Some(Dismiss::OnDrag), Dismiss::Manual, true),
        (None, Dismiss::OnDrag, true),
        (Some(Dismiss::Manual), Dismiss::OnDrag, false),
        (None, Dismiss::Manual, false),
    ] {
        let node = FocusNode::new();
        let text = TextEditingController::new();
        let x = ScrollController::new();
        let y = ScrollController::new();
        let delegate =
            TwoDimensionalChildDelegate::new(100, 100, |_| Some(SizedBox::square(CELL).into()));
        let scene = |overlay| {
            let editor: Widget = EditableText::new(text.clone())
                .focus_node(node.clone())
                .on_tap_outside(|_| {})
                .content_padding(EdgeInsets::ZERO)
                .text_direction(TextDirection::Ltr)
                .size(Size::new(800., 30.))
                .into();
            let editor = editor.with_key("grid-editor");
            let grid = TwoDimensionalScrollView::with_controllers(
                delegate.clone(),
                x.clone(),
                y.clone(),
                CELL,
                CELL,
            );
            let grid = if let Some(dismiss) = explicit {
                grid.keyboard_dismiss_behavior(dismiss)
            } else {
                grid
            };
            let mut contents = vec![Widget::from(Column::new([
                editor,
                Expanded::new(grid).into(),
            ]))];
            if overlay {
                contents.push(
                    Positioned::fill(ColoredBox::new(
                        incular_core::Color::rgba(0, 0, 0, 136),
                        SizedBox::shrink(),
                    ))
                    .into(),
                );
            }
            Directionality::new(
                TextDirection::Ltr,
                ScrollConfiguration::new(Stack::new(contents))
                    .behavior(ScrollBehavior::new().keyboard_dismiss_behavior(ambient)),
            )
            .into()
        };
        let mut contact = Contact {
            runtime: Runtime::new(scene(false)).unwrap(),
            start: Instant::now(),
            last_time: 0,
            pointer: 0,
        };
        contact.frame(0);
        assert!(!node.has_primary_focus());
        assert!(
            !contact
                .runtime
                .take_text_input_commands()
                .iter()
                .any(|event| { matches!(event, TextInputCommand::Show { .. }) })
        );
        let id = contact
            .runtime
            .tree()
            .element_with_key(&"grid-editor".into())
            .unwrap();
        let rect = contact.runtime.tree().element_bounds(id).unwrap();
        let at = rect.origin + Offset::new(rect.size.width * 0.5, rect.size.height * 0.5);
        contact.pointer += 1;
        for (phase, buttons) in [
            (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
            (PointerPhase::Up, 0),
        ] {
            contact.last_time += 10;
            contact.runtime.handle_raw_pointer_event(
                RawPointerEvent::new(
                    contact.pointer,
                    contact.pointer,
                    PointerDeviceKind::Touch,
                    buttons,
                    at,
                    phase,
                    contact.start + Duration::from_millis(contact.last_time),
                )
                .with_button(Some(PRIMARY_POINTER_BUTTON)),
            );
        }
        contact.frame(30);
        assert!(
            node.has_primary_focus(),
            "editor rect={rect:?}, focused={:?}, editor={id:?}",
            contact.runtime.focused_element()
        );
        assert!(
            contact
                .runtime
                .take_text_input_commands()
                .iter()
                .any(|event| { matches!(event, TextInputCommand::Show { .. }) })
        );
        contact.pointer += 1;
        contact.touch(PointerPhase::Down, Offset::new(400., 300.), 5);
        for step in 1..=8 {
            let distance = step as f32 * 5.;
            contact.touch(
                PointerPhase::Move,
                Offset::new(400. - distance, 300. - distance),
                16,
            );
            contact.frame(0);
        }
        contact.touch(PointerPhase::Up, Offset::new(360., 260.), 10);
        contact.frame(20);
        assert!(x.offset() > 0. || y.offset() > 0.);
        assert_eq!(
            node.has_primary_focus(),
            !dismissed,
            "{explicit:?}, {ambient:?}"
        );
        assert_eq!(
            contact
                .runtime
                .take_text_input_commands()
                .iter()
                .any(|event| { matches!(event, TextInputCommand::Hide { .. }) }),
            dismissed
        );
        let root = contact.runtime.tree().root().unwrap();
        contact
            .runtime
            .tree_mut()
            .update(root, scene(true))
            .unwrap();
        contact.frame(16);
        if dismissed {
            assert!(!node.has_primary_focus());
            assert!(
                !contact
                    .runtime
                    .take_text_input_commands()
                    .iter()
                    .any(|event| { matches!(event, TextInputCommand::Show { .. }) })
            );
        }
    }
}

#[test]
fn dual_axis_notifications_follow_the_current_controller_pair() {
    use incular_config::Axis;
    use incular_scroll::ScrollNotificationType;
    use incular_widgets::{NotificationListener, ScrollController};

    let events = Rc::new(RefCell::new(Vec::new()));
    let delegate =
        TwoDimensionalChildDelegate::new(20, 20, |_| Some(SizedBox::square(CELL).into()));
    let scene = |x: &ScrollController, y: &ScrollController| {
        let events = events.clone();
        let view = TwoDimensionalScrollView::with_controllers(
            delegate.clone(),
            x.clone(),
            y.clone(),
            CELL,
            CELL,
        );
        Directionality::new(
            TextDirection::Ltr,
            NotificationListener::new(view).on_notification(move |event| {
                if event.kind == ScrollNotificationType::Update {
                    events.borrow_mut().push((
                        event.metrics.axis,
                        event.metrics.pixels,
                        event.depth,
                    ));
                }
                false
            }),
        )
        .into()
    };
    let (old_x, old_y) = (ScrollController::new(), ScrollController::new());
    let (new_x, new_y) = (ScrollController::new(), ScrollController::new());
    let mut runtime = Runtime::new(scene(&old_x, &old_y)).unwrap();
    let bounds = Constraints::tight(WINDOW);
    runtime.run_frame(bounds).unwrap();
    assert!(old_x.jump_to(40.));
    assert!(old_y.jump_to(60.));
    assert_eq!(
        *events.borrow(),
        [(Axis::Horizontal, 40., 0), (Axis::Vertical, 60., 0)]
    );

    let root = runtime.tree().root().unwrap();
    runtime
        .tree_mut()
        .update(root, scene(&new_x, &new_y))
        .unwrap();
    runtime.run_frame(bounds).unwrap();
    events.borrow_mut().clear();
    old_x.jump_to(20.);
    old_y.jump_to(25.);
    assert!(new_y.jump_to(70.));
    assert!(new_x.jump_to(90.));
    assert_eq!(
        *events.borrow(),
        [(Axis::Vertical, 70., 0), (Axis::Horizontal, 90., 0)]
    );
}

#[test]
fn explicit_horizontal_clamp_preserves_inherited_vertical_bounce() {
    use incular_scroll::ScrollPhysics;
    use incular_widgets::ScrollConfiguration;

    let delegate = TwoDimensionalChildDelegate::new(6, 6, |_| {
        Some(SizedBox::new().width(CELL).height(CELL).into())
    });
    let mut view = TwoDimensionalScrollView::new(delegate, CELL, CELL);
    view.scrollable_mut()
        .set_axis_physics(Axis::Horizontal, Some(ScrollPhysics::clamping()));
    let x = view.scrollable().horizontal_controller();
    let y = view.scrollable().vertical_controller();
    let root = Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(view).physics(ScrollPhysics::clamping().bouncing()),
    );
    let mut contact = Contact {
        runtime: Runtime::new(Widget::from(root)).unwrap(),
        start: Instant::now(),
        last_time: 0,
        pointer: 0,
    };
    contact.frame(0);
    let start = Offset::new(100., 100.);
    for (pointer, outward) in [(1, Offset::new(1., 0.)), (2, Offset::new(0., 1.))] {
        contact.pointer = pointer;
        contact.touch(PointerPhase::Down, start, 1);
        for distance in [30., 60., 90.] {
            contact.touch(
                PointerPhase::Move,
                start + Offset::new(outward.x * distance, outward.y * distance),
                16,
            );
            contact.frame(0);
        }
        if pointer == 1 {
            assert_eq!((x.offset(), y.offset()), (0., 0.));
        } else {
            assert_eq!(x.offset(), 0.);
            assert!((y.offset() + 44.079).abs() < 0.001, "{}", y.offset());
        }
        contact.touch(
            PointerPhase::Up,
            start + Offset::new(outward.x * 90., outward.y * 90.),
            16,
        );
        contact.frame(0);
        for _ in 0..120 {
            if y.offset() == 0. && y.activity_velocity() == 0. {
                break;
            }
            contact.frame(16);
        }
        assert_eq!((x.offset(), y.offset()), (0., 0.));
    }
}

#[test]
fn grid_contacts_follow_arena_ownership_when_both_ranges_disappear() {
    use incular_core::DragStartBehavior;
    use incular_widgets::{ScrollController, ScrollPhysics};

    for (start_x, start_y, active, tappable, stationary, closed_move) in [
        (0., 0., false, false, false, 0.),
        (160., 120., false, false, false, 0.),
        (160., 120., true, true, false, 0.),
        (160., 120., false, true, false, 0.),
        (160., 120., false, true, true, 0.),
        (160., 120., false, true, false, 4.),
        (160., 120., false, true, false, 40.),
    ] {
        for mode in [DiagonalDragBehavior::None, DiagonalDragBehavior::Free] {
            if closed_move != 0. && mode != DiagonalDragBehavior::Free {
                continue;
            }
            let taps = Rc::new(std::cell::Cell::new(0));
            let x = ScrollController::new();
            let y = ScrollController::new();
            let build = |large| {
                let (rows, columns) = if large { (6, 7) } else { (3, 4) };
                let taps = taps.clone();
                let mut view = TwoDimensionalScrollView::with_controllers(
                    TwoDimensionalChildDelegate::new(rows, columns, move |vicinity| {
                        let taps = taps.clone();
                        let body = SizedBox::square(CELL);
                        let cell = if tappable {
                            Widget::from(
                                GestureDetector::new(body)
                                    .behavior(incular_widgets::HitTestBehavior::Opaque)
                                    .on_tap(move || taps.set(taps.get() + 1)),
                            )
                        } else {
                            Widget::from(body)
                        };
                        Some(if vicinity == ChildVicinity::new(1, 1) {
                            cell.with_key("grid-cell-survives-two-axis-resize")
                        } else {
                            cell
                        })
                    }),
                    x.clone(),
                    y.clone(),
                    CELL,
                    CELL,
                )
                .drag_start_behavior(DragStartBehavior::Down);
                view.scrollable_mut().set_diagonal_drag_behavior(mode);
                view.scrollable_mut()
                    .set_axis_physics(Axis::Horizontal, Some(ScrollPhysics::CLAMPING));
                view.scrollable_mut()
                    .set_axis_physics(Axis::Vertical, Some(ScrollPhysics::CLAMPING));
                Widget::from(Directionality::new(TextDirection::Ltr, view))
            };
            let mut contact = Contact {
                runtime: Runtime::new(build(true)).unwrap(),
                start: Instant::now(),
                last_time: 0,
                pointer: 1,
            };
            contact.frame(0);
            let root = contact.runtime.tree().root().unwrap();
            let positions = (x.attachment_id(), y.attachment_id());
            assert!(positions.0.is_some() && positions.1.is_some());
            let point = Offset::new(240., 200.);
            let end = Offset::new(208., 192.);
            let offsets = || (x.offset(), y.offset());
            if (start_x, start_y) != (0., 0.) {
                x.jump_to(start_x);
                y.jump_to(start_y);
                contact.frame(16);
            }
            assert_eq!(offsets(), (start_x, start_y));
            let cell_key = "grid-cell-survives-two-axis-resize".into();
            let cell = contact.runtime.tree().element_with_key(&cell_key).unwrap();
            assert_eq!(
                contact.runtime.tree().element_bounds(cell).unwrap().origin,
                Offset::new(200. - start_x, 200. - start_y),
            );
            contact.touch(PointerPhase::Down, point, 1);
            let mut current = point;
            if active {
                current = current - Offset::new(40., 10.);
                contact.touch(PointerPhase::Move, current, 15);
                contact.frame(0);
                assert_eq!(
                    offsets(),
                    if mode == DiagonalDragBehavior::None {
                        (200., 120.)
                    } else {
                        (200., 130.)
                    }
                );
            }
            for (large, expected) in [(false, 0.), (true, 600.)] {
                contact.runtime.schedule_update(root, build(large)).unwrap();
                contact.frame(16);
                assert_eq!((x.max_offset(), y.max_offset()), (expected, expected));
                assert_eq!(offsets(), (0., 0.));
                assert_eq!((x.attachment_id(), y.attachment_id()), positions);
                assert_eq!(
                    contact.runtime.tree().element_with_key(&cell_key),
                    Some(cell)
                );
                assert_eq!(
                    contact.runtime.tree().element_bounds(cell).unwrap().origin,
                    Offset::new(200., 200.),
                );
                if !large && closed_move != 0. {
                    current = current - Offset::new(closed_move, 0.);
                    contact.touch(PointerPhase::Move, current, 24);
                    contact.frame(0);
                    assert_eq!(offsets(), (0., 0.));
                    assert_eq!(taps.get(), 0);
                }
            }
            if stationary {
                contact.touch(PointerPhase::Up, point, 200);
                contact.frame(16);
                assert_eq!(offsets(), (0., 0.));
                assert_eq!(taps.get(), 1, "{mode:?}: stationary child tap");
                continue;
            }
            // Four pixels is below the default touch slop; forty is above.
            let resumes =
                !active && tappable && closed_move < 18. && mode == DiagonalDragBehavior::Free;
            current = current - Offset::new(32., 8.);
            contact.touch(PointerPhase::Move, current, 20);
            contact.frame(1);
            assert_eq!(
                offsets(),
                if resumes {
                    (32. + closed_move, 8.)
                } else {
                    (0., 0.)
                },
                "{mode:?}, active={active}, tappable={tappable}, closed_move={closed_move}: first move"
            );
            current = current - Offset::new(38., 12.);
            contact.touch(PointerPhase::Move, current, 10);
            contact.frame(0);
            let settled = if resumes {
                (70. + closed_move, 20.)
            } else {
                (0., 0.)
            };
            assert_eq!(offsets(), settled, "{mode:?}: second move");
            contact.touch(PointerPhase::Up, current, if resumes { 320 } else { 4 });
            for _ in 0..15 {
                contact.frame(16);
                assert_eq!(offsets(), settled, "{mode:?}: fling on release");
                assert_eq!((x.activity_velocity(), y.activity_velocity()), (0., 0.));
            }
            assert_eq!(taps.get(), 0, "{mode:?}: a retired drag must not tap");
            contact.pointer += 1;
            contact.touch(PointerPhase::Down, point, 1);
            contact.touch(PointerPhase::Move, end, 20);
            contact.frame(1);
            let dy = if mode == DiagonalDragBehavior::None {
                0.
            } else {
                8.
            };
            let expected = (settled.0 + 32., settled.1 + dy);
            assert_eq!(
                offsets(),
                expected,
                "{mode:?}: a fresh contact still scrolls"
            );
            contact.touch(PointerPhase::Up, end, 200);
            contact.frame(16);
            assert_eq!(taps.get(), 0);
            if tappable {
                contact.tap(Offset::new(240., 220.));
                assert_eq!(taps.get(), 1, "{mode:?}: subsequent taps still work");
            }
        }
    }
}

#[test]
fn a_nonzero_grid_contact_observes_one_axis_shrink_and_return() {
    use incular_core::DragStartBehavior;
    use incular_widgets::{ScrollController, ScrollPhysics};

    for (mode, tappable, from_down) in [DiagonalDragBehavior::None, DiagonalDragBehavior::Free]
        .into_iter()
        .flat_map(|mode| [(mode, false, true), (mode, true, true), (mode, true, false)])
    {
        let taps = Rc::new(std::cell::Cell::new(0));
        let x = ScrollController::new();
        let y = ScrollController::new();
        let build = |large| {
            let rows = 6;
            let columns = if large { 7 } else { 4 };
            let taps = taps.clone();
            let mut view = TwoDimensionalScrollView::with_controllers(
                TwoDimensionalChildDelegate::new(rows, columns, move |vicinity| {
                    let body = SizedBox::square(CELL);
                    let cell: Widget = if tappable {
                        let taps = taps.clone();
                        GestureDetector::new(body)
                            .behavior(incular_widgets::HitTestBehavior::Opaque)
                            .on_tap(move || taps.set(taps.get() + 1))
                            .into()
                    } else {
                        body.into()
                    };
                    Some(if vicinity == ChildVicinity::new(1, 1) {
                        cell.with_key("preserved-grid-cell")
                    } else {
                        cell
                    })
                }),
                x.clone(),
                y.clone(),
                CELL,
                CELL,
            );
            if from_down {
                view = view.drag_start_behavior(DragStartBehavior::Down);
            }
            view.scrollable_mut().set_diagonal_drag_behavior(mode);
            view.scrollable_mut()
                .set_axis_physics(Axis::Horizontal, Some(ScrollPhysics::CLAMPING));
            view.scrollable_mut()
                .set_axis_physics(Axis::Vertical, Some(ScrollPhysics::CLAMPING));
            Widget::from(Directionality::new(TextDirection::Ltr, view))
        };
        let mut contact = Contact {
            runtime: Runtime::new(build(true)).unwrap(),
            start: Instant::now(),
            last_time: 0,
            pointer: 1,
        };
        contact.frame(0);
        let root = contact.runtime.tree().root().unwrap();
        let positions = (x.attachment_id(), y.attachment_id());
        assert!(positions.0.is_some() && positions.1.is_some());
        let point = Offset::new(240., 200.);
        let end = Offset::new(208., 192.);
        let offsets = || (x.offset(), y.offset());
        x.jump_to(140.);
        y.jump_to(100.);
        contact.frame(16);
        assert_eq!(offsets(), (140., 100.));
        let key = "preserved-grid-cell".into();
        let cell = contact.runtime.tree().element_with_key(&key).unwrap();
        assert_eq!(
            contact.runtime.tree().element_bounds(cell).unwrap().origin,
            Offset::new(60., 100.)
        );
        contact.touch(PointerPhase::Down, point, 1);
        let mut samples = Vec::new();
        for (large, expected) in [(false, 0.), (true, 600.)] {
            contact.runtime.schedule_update(root, build(large)).unwrap();
            contact.frame(16);
            assert_eq!((x.max_offset(), y.max_offset()), (expected, 600.));
            assert_eq!((x.attachment_id(), y.attachment_id()), positions);
            assert_eq!(contact.runtime.tree().element_with_key(&key), Some(cell));
            assert_eq!(
                contact.runtime.tree().element_bounds(cell).unwrap().origin,
                Offset::new(200., 100.)
            );
            samples.push(offsets());
        }
        contact.touch(PointerPhase::Move, end, 70);
        contact.frame(1);
        samples.push(offsets());
        let second = Offset::new(176., 168.);
        contact.touch(PointerPhase::Move, second, 20);
        contact.frame(1);
        samples.push(offsets());
        contact.touch(PointerPhase::Up, second, 310);
        contact.frame(16);
        samples.push(offsets());
        contact.pointer += 1;
        contact.touch(PointerPhase::Down, point, 1);
        contact.touch(PointerPhase::Move, end, 20);
        contact.frame(1);
        samples.push(offsets());
        contact.touch(PointerPhase::Up, end, 380);
        let (first, second, fresh) = match (mode, tappable, from_down) {
            (DiagonalDragBehavior::None, _, true) => ((0., 108.), (0., 132.), (32., 132.)),
            (DiagonalDragBehavior::None, _, false) => ((0., 100.), (0., 124.), (0., 124.)),
            (DiagonalDragBehavior::Free, true, true) => ((32., 108.), (64., 132.), (96., 140.)),
            (DiagonalDragBehavior::Free, true, false) => ((0., 100.), (32., 124.), (32., 124.)),
            _ => ((0., 100.), (0., 100.), (32., 108.)),
        };
        let expected = [(0., 100.), (0., 100.), first, second, second, fresh];
        assert_eq!(
            samples, expected,
            "{mode:?}, tappable={tappable}, from_down={from_down}"
        );
        assert_eq!(taps.get(), 0);
    }
}

#[test]
fn rearming_a_free_pan_does_not_cancel_the_pressed_cell() {
    use incular_core::DragStartBehavior;
    use incular_widgets::{ScrollController, ScrollPhysics};
    use std::cell::Cell;

    let x = ScrollController::new();
    let y = ScrollController::new();
    let taps = Rc::new(Cell::new(0));
    let scene = |columns| {
        let counter = taps.clone();
        let delegate = TwoDimensionalChildDelegate::new(6, columns, move |vicinity| {
            let body = SizedBox::square(CELL);
            Some(if vicinity == ChildVicinity::new(1, 1) {
                let counter = counter.clone();
                Widget::from(
                    GestureDetector::new(body)
                        .behavior(incular_widgets::HitTestBehavior::Opaque)
                        .on_tap(move || counter.set(counter.get() + 1)),
                )
                .with_key("still-pressed-cell")
            } else {
                body.into()
            })
        });
        let mut view =
            TwoDimensionalScrollView::with_controllers(delegate, x.clone(), y.clone(), CELL, CELL)
                .drag_start_behavior(DragStartBehavior::Down);
        view.scrollable_mut()
            .set_diagonal_drag_behavior(DiagonalDragBehavior::Free);
        view.scrollable_mut()
            .set_physics(ScrollPhysics::CLAMPING, ScrollPhysics::CLAMPING);
        Widget::from(Directionality::new(TextDirection::Ltr, view))
    };
    let mut contact = Contact {
        runtime: Runtime::new(scene(7)).unwrap(),
        start: Instant::now(),
        last_time: 0,
        pointer: 1,
    };
    contact.frame(0);
    let root = contact.runtime.tree().root().unwrap();
    let key = "still-pressed-cell".into();
    let cell = contact.runtime.tree().element_with_key(&key).unwrap();
    let point = Offset::new(300., 300.);
    contact.touch(PointerPhase::Down, point, 1);
    for columns in [4, 7] {
        contact
            .runtime
            .schedule_update(root, scene(columns))
            .unwrap();
        contact.frame(16);
        assert_eq!(x.max_offset(), (columns - 4) as f32 * CELL);
        assert_eq!(contact.runtime.tree().element_with_key(&key), Some(cell));
    }
    assert_eq!(taps.get(), 0);
    contact.touch(PointerPhase::Up, point, 20);
    contact.frame(16);
    assert_eq!(taps.get(), 1);
    assert_eq!((x.offset(), y.offset()), (0., 0.));
}
