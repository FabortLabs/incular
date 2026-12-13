use std::time::Duration;

use incular_config::Constraints;
use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Size, time::Instant};
use incular_gestures::PointerEvent;
use incular_widgets::{
    TwoDimensionalChildDelegate, TwoDimensionalScrollView, Widget, internal::WidgetTree,
};

fn mounted_view() -> (
    WidgetTree,
    incular_widgets::ScrollController,
    incular_widgets::ScrollController,
) {
    let delegate = TwoDimensionalChildDelegate::new(10, 10, |_| {
        Some(Widget::box_(Size::new(200.0, 200.0), Color::WHITE))
    });
    let view = TwoDimensionalScrollView::new(delegate, 200.0, 200.0);
    let h = view.scrollable().horizontal_controller();
    let v = view.scrollable().vertical_controller();
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    frame(&mut tree);
    (tree, h, v)
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800.0, 600.0)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
}

fn drag(tree: &mut WidgetTree, pointer: u64, delta: Offset) {
    // Flutter tester.drag first moves to the 20 px slop box edge, then
    // its extension on the other axis if the vector crosses that too.
    let mut steps: Vec<_> = [delta.x.abs(), delta.y.abs()]
        .into_iter()
        .filter(|&value| value > 20.0)
        .map(|value| 20.0 / value)
        .collect();
    steps.sort_by(f32::total_cmp);
    steps.dedup();
    steps.push(1.0);
    let origin = Offset::new(400.0, 300.0);
    let now = Instant::now();
    for (i, (phase, position)) in [(PointerPhase::Down, origin)]
        .into_iter()
        .chain(steps.into_iter().map(|fraction| {
            (
                PointerPhase::Move,
                origin + Offset::new(delta.x * fraction, delta.y * fraction),
            )
        }))
        .chain([(PointerPhase::Up, origin + delta)])
        .enumerate()
    {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer,
                position,
                phase,
                time: now + Duration::from_millis(i as u64 * 200),
            },
        );
    }
    frame(tree);
}

#[test]
fn default_drag_locks_to_the_first_axis_crossing_slop_like_flutter() {
    let (mut tree, h, v) = mounted_view();
    assert_eq!((h.offset(), v.offset()), (0.0, 0.0));
    for (index, (delta, expected)) in [
        (Offset::new(0.0, -100.0), (0.0, 80.0)),
        (Offset::new(-100.0, 0.0), (80.0, 80.0)),
        (Offset::new(-10.0, -50.0), (80.0, 110.0)),
        (Offset::new(-50.0, -10.0), (110.0, 110.0)),
        (Offset::new(-20.0, -50.0), (110.0, 140.0)),
        (Offset::new(-50.0, -20.0), (140.0, 140.0)),
    ]
    .into_iter()
    .enumerate()
    {
        drag(&mut tree, index as u64 + 1, delta);
        assert_eq!(
            (h.offset(), v.offset()),
            expected,
            "gesture {index} delta {delta:?}"
        );
    }
}

#[test]
fn free_pan_routes_both_positions_until_the_shared_recognizer_retires() {
    use incular_config::Axis;
    use incular_scroll::{ScrollController, ScrollPhysics};
    use incular_widgets::DiagonalDragBehavior;

    for disabled_axes in [
        &[][..],
        &[Axis::Horizontal],
        &[Axis::Vertical],
        &[Axis::Horizontal, Axis::Vertical],
    ] {
        for timed in [false, true] {
            let horizontal = ScrollController::new();
            let vertical = ScrollController::new();
            let view = |disabled| -> Widget {
                let delegate = TwoDimensionalChildDelegate::new(10, 10, |_| {
                    Some(Widget::box_(Size::new(200., 200.), Color::WHITE))
                });
                let mut view = TwoDimensionalScrollView::with_controllers(
                    delegate,
                    horizontal.clone(),
                    vertical.clone(),
                    200.,
                    200.,
                );
                let scrollable = view.scrollable_mut();
                scrollable.set_diagonal_drag_behavior(DiagonalDragBehavior::Free);
                scrollable.set_physics(ScrollPhysics::clamping(), ScrollPhysics::clamping());
                if disabled {
                    for &axis in disabled_axes {
                        scrollable.set_axis_physics(axis, Some(ScrollPhysics::NEVER_SCROLLABLE));
                    }
                }
                view.into()
            };
            let sample = || {
                (
                    horizontal.offset(),
                    vertical.offset(),
                    horizontal.current_activity_id().is_some(),
                    vertical.current_activity_id().is_some(),
                )
            };
            let mut tree = WidgetTree::new();
            let root = tree.mount(view(false)).expect("mount");
            frame(&mut tree);
            let start = Instant::now();
            let event = |tree: &mut WidgetTree, pointer, phase, x, y, ms| {
                tree.dispatch_pointer_gesture_in_window(
                    0,
                    1,
                    PointerDeviceKind::Touch,
                    PointerEvent {
                        pointer,
                        position: Offset::new(x, y),
                        phase,
                        time: start + Duration::from_millis(if timed { ms } else { 0 }),
                    },
                )
            };
            event(&mut tree, 1, PointerPhase::Down, 240., 200., 0);
            event(&mut tree, 1, PointerPhase::Move, 215., 175., 20);
            frame(&mut tree);
            event(&mut tree, 1, PointerPhase::Move, 190., 150., 40);
            frame(&mut tree);
            assert_eq!(sample(), (50., 50., true, true));
            let retires = disabled_axes.contains(&Axis::Vertical);
            let blocks_all_pan = disabled_axes.len() == 2;
            let moved = if retires { 50. } else { 75. };
            tree.update(root, view(true)).expect("disable axis");
            frame(&mut tree);
            assert_eq!(
                sample(),
                (50., 50., !retires, !retires),
                "{disabled_axes:?}"
            );
            event(&mut tree, 1, PointerPhase::Move, 165., 125., 60);
            frame(&mut tree);
            assert_eq!(
                sample(),
                (moved, moved, !retires, !retires),
                "{disabled_axes:?}"
            );
            event(&mut tree, 1, PointerPhase::Cancel, 165., 125., 80);
            frame(&mut tree);
            let ballistic = timed && !retires;
            assert_eq!(sample(), (moved, moved, ballistic, ballistic));
            event(&mut tree, 2, PointerPhase::Down, 240., 200., 100);
            event(&mut tree, 2, PointerPhase::Move, 215., 175., 120);
            frame(&mut tree);
            event(&mut tree, 2, PointerPhase::Move, 190., 150., 140);
            frame(&mut tree);
            let next = moved + if blocks_all_pan { 0. } else { 50. };
            assert_eq!(
                sample(),
                (next, next, !blocks_all_pan, !blocks_all_pan),
                "{disabled_axes:?}"
            );
            tree.update(root, view(false)).expect("reenable axes");
            frame(&mut tree);
            let survives = disabled_axes.is_empty();
            assert_eq!(
                sample(),
                (next, next, survives, survives),
                "{disabled_axes:?}"
            );
            event(&mut tree, 2, PointerPhase::Move, 165., 125., 160);
            frame(&mut tree);
            let final_offset = next + if survives { 25. } else { 0. };
            assert_eq!(sample(), (final_offset, final_offset, survives, survives));
            event(&mut tree, 2, PointerPhase::Cancel, 165., 125., 180);
        }
    }
}

#[test]
fn a_grid_mode_change_retires_only_incompatible_recognizer_topology() {
    use incular_scroll::{ScrollController, ScrollPhysics};
    use incular_widgets::DiagonalDragBehavior::{
        self, Free, None, WeightedContinuous, WeightedEvent,
    };

    for (before, after) in [
        (Free, None),
        (None, Free),
        (WeightedEvent, WeightedContinuous),
        (WeightedEvent, Free),
        (Free, WeightedContinuous),
    ] {
        for more_motion in [false, true] {
            let horizontal = ScrollController::new();
            let vertical = ScrollController::new();
            let view = |mode| {
                let delegate = TwoDimensionalChildDelegate::new(10, 10, |_| {
                    Some(Widget::box_(Size::new(200., 200.), Color::WHITE))
                });
                let mut view = TwoDimensionalScrollView::with_controllers(
                    delegate,
                    horizontal.clone(),
                    vertical.clone(),
                    200.,
                    200.,
                );
                view.scrollable_mut().set_diagonal_drag_behavior(mode);
                view.scrollable_mut()
                    .set_physics(ScrollPhysics::clamping(), ScrollPhysics::clamping());
                Widget::from(view)
            };
            let offsets = || (horizontal.offset(), vertical.offset());
            let activities = || {
                (
                    horizontal.current_activity_id(),
                    vertical.current_activity_id(),
                )
            };
            let mut tree = WidgetTree::new();
            let root = tree.mount(view(before)).expect("mount");
            frame(&mut tree);
            let start = Instant::now();
            let send = |tree: &mut WidgetTree, pointer, phase, x, y, ms| {
                tree.dispatch_pointer_gesture_in_window(
                    0,
                    1,
                    PointerDeviceKind::Touch,
                    PointerEvent {
                        pointer,
                        position: Offset::new(x, y),
                        phase,
                        time: start + Duration::from_millis(ms),
                    },
                );
            };

            send(&mut tree, 1, PointerPhase::Down, 240., 200., 0);
            send(&mut tree, 1, PointerPhase::Move, 210., 188., 20);
            frame(&mut tree);
            send(&mut tree, 1, PointerPhase::Move, 180., 176., 40);
            frame(&mut tree);
            let old_pixels = offsets();
            let old_activities = activities();
            assert!(old_activities.0.is_some());

            tree.update(root, view(after)).expect("change mode");
            frame(&mut tree);
            assert_eq!(offsets(), old_pixels);
            let topology_changed =
                before == DiagonalDragBehavior::None || after == DiagonalDragBehavior::None;
            if topology_changed {
                assert_eq!(
                    activities(),
                    (Option::None, Option::None),
                    "{before:?} → {after:?}"
                );
            } else {
                assert_eq!(
                    activities(),
                    old_activities,
                    "a compatible pan keeps its activity IDs"
                );
            }
            let (x, y) = if more_motion && !topology_changed {
                (175., 66.)
            } else if more_motion {
                (150., 164.)
            } else {
                (180., 176.)
            };
            if more_motion {
                send(&mut tree, 1, PointerPhase::Move, x, y, 60);
                frame(&mut tree);
                if topology_changed {
                    assert_eq!(offsets(), old_pixels);
                } else {
                    let expected_x = old_pixels.0 + if after == Free { 5. } else { 0. };
                    assert_eq!(offsets(), (expected_x, old_pixels.1 + 110.));
                }
            }
            send(
                &mut tree,
                1,
                PointerPhase::Up,
                x,
                y,
                if more_motion { 80 } else { 60 },
            );
            if topology_changed {
                tree.pump_scroll_flings(start + Duration::from_millis(80), false);
                tree.pump_scroll_flings(start + Duration::from_millis(160), false);
                assert_eq!(
                    offsets(),
                    old_pixels,
                    "retired velocity cannot move the new mode"
                );
                assert_eq!(activities(), (Option::None, Option::None));

                send(&mut tree, 2, PointerPhase::Down, 240., 200., 500);
                send(&mut tree, 2, PointerPhase::Move, 210., 188., 520);
                frame(&mut tree);
                send(&mut tree, 2, PointerPhase::Move, 180., 176., 540);
                frame(&mut tree);
                let fresh = match after {
                    Free => (60., 24.),
                    None => (30., 0.),
                    _ => unreachable!(),
                };
                assert_eq!(offsets(), (old_pixels.0 + fresh.0, old_pixels.1 + fresh.1));
                send(&mut tree, 2, PointerPhase::Cancel, 180., 176., 2_000);
            }
        }
    }
}
