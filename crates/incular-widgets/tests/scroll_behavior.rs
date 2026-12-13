//! Flutter's `ScrollBehavior` (`widgets/scroll_configuration.dart`) and the
//! `ScrollConfiguration` that hands it to descendant scroll views.

use std::time::{Duration, Instant};

use incular_config::{Constraints, TargetPlatform};
use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Size};
use incular_gestures::VelocityTrackerKind;
use incular_scroll::{ScrollController, ScrollDecelerationRate, ScrollPhysics};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{
    AndroidOverscrollIndicator, GestureDetector, ListView, MultitouchDragStrategy, ScrollBehavior,
    ScrollConfiguration, SizedBox, Widget,
};

fn on(platform: TargetPlatform) -> ScrollBehavior {
    ScrollBehavior::new().platform(platform)
}

#[test]
fn physics_follow_the_platform() {
    assert_eq!(
        on(TargetPlatform::Ios).get_scroll_physics(),
        ScrollPhysics::clamping().bouncing().range_maintaining()
    );
    assert_eq!(
        on(TargetPlatform::MacOs).get_scroll_physics(),
        ScrollPhysics::clamping()
            .bouncing_with(ScrollDecelerationRate::Fast)
            .range_maintaining()
    );
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Linux,
        TargetPlatform::Windows,
    ] {
        assert_eq!(
            on(platform).get_scroll_physics(),
            ScrollPhysics::clamping().range_maintaining()
        );
    }
    let fixed = ScrollPhysics::clamping().never_scrollable();
    assert_eq!(
        on(TargetPlatform::Ios).physics(fixed).get_scroll_physics(),
        fixed
    );
}

#[test]
fn platform_policies_match_flutter() {
    // `_kTouchLikeDeviceTypes`: no mouse.
    let behavior = ScrollBehavior::new();
    assert!(!behavior.accepts_drag(PointerDeviceKind::Mouse));
    for kind in [
        PointerDeviceKind::Touch,
        PointerDeviceKind::Stylus,
        PointerDeviceKind::InvertedStylus,
        PointerDeviceKind::Trackpad,
        PointerDeviceKind::Unknown,
    ] {
        assert!(behavior.accepts_drag(kind));
    }
    assert!(
        behavior
            .clone()
            .drag_devices([PointerDeviceKind::Mouse])
            .accepts_drag(PointerDeviceKind::Mouse)
    );
    // Scrollbars on desktop, glow on Android and Fuchsia.
    for platform in [
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        assert!(on(platform).shows_scrollbar());
        assert_eq!(on(platform).overscroll_indicator(), None);
    }
    for platform in [TargetPlatform::Android, TargetPlatform::Fuchsia] {
        assert!(!on(platform).shows_scrollbar());
        assert_eq!(
            on(platform).overscroll_indicator(),
            Some(AndroidOverscrollIndicator::Glow)
        );
    }
    assert!(!on(TargetPlatform::Ios).shows_scrollbar());
    assert!(
        !on(TargetPlatform::Linux)
            .scrollbars(false)
            .shows_scrollbar()
    );
    assert_eq!(
        on(TargetPlatform::Android)
            .overscroll(false)
            .overscroll_indicator(),
        None
    );
    // Velocity trackers and multitouch strategies.
    assert_eq!(
        on(TargetPlatform::Ios).velocity_tracker(),
        VelocityTrackerKind::IosScrollViewFling
    );
    assert_eq!(
        on(TargetPlatform::MacOs).velocity_tracker(),
        VelocityTrackerKind::MacOsScrollViewFling
    );
    assert_eq!(
        on(TargetPlatform::Linux).velocity_tracker(),
        VelocityTrackerKind::LeastSquares
    );
    assert_eq!(
        on(TargetPlatform::Ios).get_multitouch_drag_strategy(),
        MultitouchDragStrategy::AverageBoundaryPointers
    );
    assert_eq!(
        on(TargetPlatform::Android).get_multitouch_drag_strategy(),
        MultitouchDragStrategy::LatestPointer
    );
}

fn list(controller: &ScrollController) -> Widget {
    ListView::new(
        (0..10)
            .map(|_| Widget::box_(Size::new(100., 40.), Color::WHITE))
            .collect::<Vec<_>>(),
    )
    .controller(controller.clone())
    .into()
}

fn drag(tree: &mut WidgetTree, kind: PointerDeviceKind, from: f32, to: f32) {
    let base = Instant::now();
    let steps = [from, from, (from + to) / 2., to, to];
    for (index, y) in steps.iter().enumerate() {
        let phase = match index {
            0 => PointerPhase::Down,
            4 => PointerPhase::Up,
            _ => PointerPhase::Move,
        };
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            kind,
            incular_gestures::PointerEvent {
                pointer: 1,
                position: Offset::new(50., *y),
                phase,
                // Slow enough that the release is not a fling.
                time: base + Duration::from_millis(index as u64 * 500),
            },
        );
    }
}

fn mount(widget: Widget) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(widget).expect("mount");
    tree.layout(Constraints::tight(Size::new(100., 100.)))
        .expect("layout");
    tree
}

#[test]
fn a_mouse_does_not_drag_scroll_by_default() {
    let controller = ScrollController::new();
    let mut tree = mount(list(&controller));
    drag(&mut tree, PointerDeviceKind::Mouse, 90., 10.);
    assert_eq!(controller.offset(), 0.);
    drag(&mut tree, PointerDeviceKind::Touch, 90., 10.);
    assert!(controller.offset() > 0.);
}

#[test]
fn a_gesture_detector_around_a_list_does_not_block_its_drag() {
    // Flutter: every `Scrollable` above the hit joins the arena, wherever
    // the application's own detectors sit. An app-wide tap detector
    // (dismissing a keyboard, say) must not hide the list below it.
    let controller = ScrollController::new();
    let mut tree = mount(GestureDetector::new(list(&controller)).on_tap(|| {}).into());
    drag(&mut tree, PointerDeviceKind::Touch, 90., 10.);
    assert!(controller.offset() > 0.);
}

#[test]
fn a_configuration_can_let_the_mouse_drag() {
    let controller = ScrollController::new();
    let mut tree = mount(
        ScrollConfiguration::new(list(&controller))
            .behavior(ScrollBehavior::new().drag_devices([PointerDeviceKind::Mouse]))
            .into(),
    );
    drag(&mut tree, PointerDeviceKind::Mouse, 90., 10.);
    assert!(controller.offset() > 0.);
}

#[test]
fn views_without_physics_take_the_configurations() {
    // Bouncing physics let a drag pull the list past its start.
    let controller = ScrollController::new();
    let mut tree = mount(
        ScrollConfiguration::new(list(&controller))
            .behavior(on(TargetPlatform::Ios))
            .into(),
    );
    drag(&mut tree, PointerDeviceKind::Touch, 10., 90.);
    assert!(controller.offset() < 0.);
    // Clamping physics stop at the start; a view's own physics win.
    let controller = ScrollController::new();
    let mut tree = mount(
        ScrollConfiguration::new(
            ListView::new(
                (0..10)
                    .map(|_| Widget::box_(Size::new(100., 40.), Color::WHITE))
                    .collect::<Vec<_>>(),
            )
            .controller(controller.clone())
            .physics(ScrollPhysics::clamping()),
        )
        .behavior(on(TargetPlatform::Ios))
        .into(),
    );
    drag(&mut tree, PointerDeviceKind::Touch, 10., 90.);
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn horizontal_scrollbars_can_be_left_out() {
    // Material's `buildScrollbar` gives only vertical scroll views a
    // scrollbar; the base behavior gives both axes one on desktop.
    let row = |controller: &ScrollController| -> Widget {
        controller.set_scrollbar_thumb_visibility(true);
        ListView::new(
            (0..10)
                .map(|_| Widget::box_(Size::new(40., 100.), Color::WHITE))
                .collect::<Vec<_>>(),
        )
        .scroll_direction(incular_config::Axis::Horizontal)
        .controller(controller.clone())
        .into()
    };
    let visible = |behavior: ScrollBehavior| {
        let controller = ScrollController::new();
        let mut tree = mount(
            ScrollConfiguration::new(row(&controller))
                .behavior(behavior)
                .into(),
        );
        let start = Instant::now();
        tree.pump_scrollbar_fades(start);
        tree.pump_scrollbar_fades(start + Duration::from_millis(300));
        // A horizontal view's track runs along the bottom edge, its thumb
        // at the leading end.
        let hit = tree.scrollbar_pointer(PointerPhase::Down, Offset::new(5., 97.));
        tree.scrollbar_pointer(PointerPhase::Up, Offset::new(5., 97.));
        hit
    };
    assert!(visible(on(TargetPlatform::Linux)));
    assert!(!visible(
        on(TargetPlatform::Linux).horizontal_scrollbars(false)
    ));
}

fn drag_along(tree: &mut WidgetTree, from: Offset, to: Offset) {
    let base = Instant::now();
    let middle = Offset::new((from.x + to.x) / 2., (from.y + to.y) / 2.);
    let steps = [from, from, middle, to, to];
    for (index, position) in steps.into_iter().enumerate() {
        let phase = match index {
            0 => PointerPhase::Down,
            4 => PointerPhase::Up,
            _ => PointerPhase::Move,
        };
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            incular_gestures::PointerEvent {
                pointer: 1,
                position,
                phase,
                time: base + Duration::from_millis(index as u64 * 500),
            },
        );
    }
}

#[test]
fn a_drag_across_a_nested_list_scrolls_the_list_on_that_axis() {
    // Flutter: each `Scrollable` is its own axis recognizer, so a vertical
    // drag that starts on a horizontal row scrolls the page around it.
    let page = ScrollController::new();
    let row = ScrollController::new();
    let row_view: Widget = ListView::new(
        (0..10)
            .map(|_| Widget::box_(Size::new(40., 40.), Color::WHITE))
            .collect::<Vec<_>>(),
    )
    .scroll_direction(incular_config::Axis::Horizontal)
    .controller(row.clone())
    .into();
    // The row sits at y 40..80.
    let mut children = vec![
        Widget::box_(Size::new(100., 40.), Color::WHITE),
        SizedBox::from_dimensions(Some(100.), Some(40.), Some(row_view)).into(),
    ];
    children.extend((0..10).map(|_| Widget::box_(Size::new(100., 40.), Color::WHITE)));
    let mut tree = mount(ListView::new(children).controller(page.clone()).into());
    drag_along(&mut tree, Offset::new(50., 75.), Offset::new(50., 5.));
    assert!(
        page.offset() > 0.,
        "vertical drag on the row scrolls the page"
    );
    assert_eq!(row.offset(), 0.);
    page.jump_to(0.);
    drag_along(&mut tree, Offset::new(90., 60.), Offset::new(10., 60.));
    assert!(row.offset() > 0., "horizontal drag scrolls the row");
    assert_eq!(page.offset(), 0.);
}

#[test]
fn explicit_scrollbar_requires_a_controller_only_on_platforms_where_it_is_enabled() {
    use incular_config::AxisDirection;
    use incular_widgets::{ScrollableDetails, internal::RenderKind};

    let child = Widget::box_(Size::new(100., 100.), Color::WHITE);
    let details = ScrollableDetails::new(AxisDirection::Down);
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
    ] {
        assert_eq!(on(platform).build_scrollbar(child.clone(), &details), child);
    }
    let with_controller = ScrollableDetails {
        controller: Some(ScrollController::new()),
        ..details.clone()
    };
    for platform in [
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let behavior = on(platform);
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            behavior.build_scrollbar(child.clone(), &details)
        }))
        .expect_err("the enabled desktop scrollbar requires a controller");
        let diagnostic = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied());
        assert_eq!(diagnostic, Some("details.controller != null"));

        let tree = mount(behavior.build_scrollbar(child.clone(), &with_controller));
        let root = tree.root().unwrap();
        let render = tree.render_id(root).unwrap();
        assert!(matches!(
            tree.render_object_kind(render),
            Some(RenderKind::RawScrollbar { .. })
        ));
        assert_eq!(
            behavior
                .scrollbars(false)
                .build_scrollbar(child.clone(), &details),
            child
        );
    }
}

#[test]
fn changing_the_inherited_policy_updates_the_existing_scroll_position_and_its_readers() {
    use incular_widgets::{Builder, SingleChildScrollView};
    use std::{cell::RefCell, rc::Rc};

    let captured = Rc::new(RefCell::new(Vec::new()));
    let reader = Builder::new({
        let captured = captured.clone();
        move |context| {
            captured.borrow_mut().push(ScrollConfiguration::of(context));
            Widget::from(SizedBox::new().height(1000.))
        }
    });
    let controller = ScrollController::new();
    let scroll = Widget::from(SingleChildScrollView::new(reader).controller(controller.clone()));
    let make = |behavior| Widget::from(ScrollConfiguration::new(scroll.clone()).behavior(behavior));
    let mut tree = WidgetTree::new();
    let initial = on(TargetPlatform::Android).physics(ScrollPhysics::CLAMPING);
    let root = tree.mount(make(initial.clone())).unwrap();
    let limits = Constraints::tight(Size::new(800., 600.));
    tree.layout(limits).unwrap();
    let position = controller
        .attachment_id()
        .expect("scroll view owns the position");
    assert_eq!(controller.metrics().viewport_dimension, 600.);
    assert_eq!(controller.metrics().extent_after(), 400.);
    assert_eq!(controller.attached_physics(), ScrollPhysics::CLAMPING);
    let initial_builds = captured.borrow().len();
    assert!(initial_builds > 0);
    assert_eq!(
        captured.borrow().last().unwrap().velocity_tracker(),
        VelocityTrackerKind::LeastSquares
    );

    let equivalent = on(TargetPlatform::Android).physics(ScrollPhysics::CLAMPING);
    assert!(!equivalent.should_notify(&initial));
    tree.update(root, make(equivalent)).unwrap();
    tree.layout(limits).unwrap();
    assert_eq!(
        captured.borrow().len(),
        initial_builds,
        "an equivalent copy does not rebuild the reader"
    );

    let bouncing = ScrollPhysics::clamping().bouncing();
    let updated = initial
        .clone()
        .physics(bouncing)
        .velocity_tracker_kind(VelocityTrackerKind::IosScrollViewFling);
    assert!(updated.should_notify(&initial));
    tree.update(root, make(updated)).unwrap();
    tree.layout(limits).unwrap();
    assert!(captured.borrow().len() > initial_builds);
    assert_eq!(
        captured.borrow().last().unwrap().velocity_tracker(),
        VelocityTrackerKind::IosScrollViewFling
    );
    assert_eq!(controller.attached_physics(), bouncing);
    assert_eq!(controller.attachment_id(), Some(position));
    assert_eq!(controller.metrics().viewport_dimension, 600.);
    assert_eq!(controller.metrics().extent_after(), 400.);
}

fn pull_android_edge_and_count_glows(tree: &mut WidgetTree) -> usize {
    use incular_rendering::PaintCommand;
    let start = Instant::now();
    for step in 0..=10 {
        let time = start + Duration::from_millis(step * 20);
        tree.dispatch_gesture(incular_gestures::PointerEvent {
            pointer: 1,
            position: Offset::new(50., 20. + step as f32 * 6.),
            phase: if step == 0 {
                PointerPhase::Down
            } else {
                PointerPhase::Move
            },
            time,
        });
        tree.update_compositor(time).unwrap();
        tree.layout(Constraints::tight(Size::new(100., 100.)))
            .unwrap();
    }
    let paint = tree.paint();
    assert!(
        !paint
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushMatrixFilter { .. }))
    );
    paint
        .expanded()
        .commands()
        .iter()
        .filter(|command| matches!(command, PaintCommand::FillPath { .. }))
        .count()
}

#[test]
fn the_android_widget_default_paints_a_glow_not_a_stretch() {
    use incular_widgets::ScrollableDetails;
    for explicit in [false, true] {
        let android = on(TargetPlatform::Android);
        let controller = ScrollController::new();
        let view = list(&controller);
        let child = if explicit {
            android.build_overscroll_indicator(
                ScrollConfiguration::new(view).behavior(android.clone().overscroll(false)),
                &ScrollableDetails::vertical(false),
            )
        } else {
            ScrollConfiguration::new(view).behavior(android).into()
        };
        let mut tree = mount(child);
        assert_eq!(
            pull_android_edge_and_count_glows(&mut tree),
            1,
            "explicit decorator: {explicit}"
        );
        assert_eq!(controller.offset(), 0.);
    }
}

#[test]
fn live_multitouch_policy_changes_the_same_drag_on_every_platform() {
    use incular_config::TextDirection;
    use incular_widgets::Directionality;

    let apple = [TargetPlatform::Ios, TargetPlatform::MacOs];
    let other = [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Linux,
        TargetPlatform::Windows,
    ];
    for platform in apple.into_iter().chain(other) {
        let default = on(platform);
        let (first_moves, default_offset) = if platform.is_apple() {
            ([-40., -50.], 50.)
        } else {
            ([-50., -40.], 40.)
        };
        let cases = [
            (
                [-50., -50.],
                50.,
                MultitouchDragStrategy::SumAllPointers,
                [-50., -50.],
                150.,
            ),
            if platform.is_apple() {
                (
                    first_moves,
                    default_offset,
                    MultitouchDragStrategy::LatestPointer,
                    [-50., -40.],
                    90.,
                )
            } else {
                (
                    first_moves,
                    default_offset,
                    MultitouchDragStrategy::AverageBoundaryPointers,
                    [-70., -60.],
                    110.,
                )
            },
        ];
        for (first, before, strategy, after, final_offset) in cases {
            let controller = ScrollController::new();
            let child = Widget::from(
                ListView::new(vec![Widget::box_(Size::new(1000., 1000.), Color::WHITE)])
                    .controller(controller.clone()),
            );
            let make = |policy| {
                Widget::from(Directionality::new(
                    TextDirection::Ltr,
                    ScrollConfiguration::new(child.clone()).behavior(policy),
                ))
            };
            let mut tree = WidgetTree::new();
            let root = tree.mount(make(default.clone())).unwrap();
            let limits = Constraints::tight(Size::new(800., 600.));
            tree.layout(limits).unwrap();
            let attached = controller.attachment_id();
            assert_eq!(controller.offset(), 0.);
            let start = Instant::now();
            let mut frame = 0;
            let mut touch = |tree: &mut WidgetTree, pointer, phase, y| {
                frame += 1;
                let time = start + Duration::from_millis(frame * 16);
                // Flutter's zero-duration pumps share one system-frame stamp.
                tree.set_scroll_drag_frame_time(start);
                tree.dispatch_pointer_gesture_in_window(
                    0,
                    1,
                    PointerDeviceKind::Touch,
                    incular_gestures::PointerEvent {
                        pointer,
                        position: Offset::new(400., y),
                        phase,
                        time,
                    },
                );
                tree.update_compositor(time).unwrap();
                tree.layout(limits).unwrap();
            };
            for pointer in [1, 2] {
                touch(&mut tree, pointer, PointerPhase::Down, 300.);
            }
            for (i, movement) in first.into_iter().enumerate() {
                touch(&mut tree, i as u64 + 1, PointerPhase::Move, 300. + movement);
            }
            assert_eq!(
                controller.offset(),
                before,
                "{platform:?} default before switching to {strategy:?}"
            );
            tree.update(
                root,
                make(default.clone().multitouch_drag_strategy(strategy)),
            )
            .unwrap();
            tree.layout(limits).unwrap();
            assert_eq!(controller.attachment_id(), attached);
            for (i, movement) in after.into_iter().enumerate() {
                touch(
                    &mut tree,
                    i as u64 + 1,
                    PointerPhase::Move,
                    300. + first[i] + movement,
                );
            }
            assert_eq!(
                controller.offset(),
                final_offset,
                "{platform:?} after switching to {strategy:?}"
            );
            for pointer in [1, 2] {
                touch(&mut tree, pointer, PointerPhase::Cancel, 300.);
            }
        }
    }
}

#[test]
fn scroll_behavior_clones_keep_the_override_that_allowed_mouse_drags() {
    let defaults = on(TargetPlatform::Android);
    assert_eq!(
        defaults.get_drag_devices(),
        &[
            PointerDeviceKind::Touch,
            PointerDeviceKind::Stylus,
            PointerDeviceKind::InvertedStylus,
            PointerDeviceKind::Trackpad,
            PointerDeviceKind::Unknown,
        ]
    );
    let all = [
        PointerDeviceKind::Mouse,
        PointerDeviceKind::Touch,
        PointerDeviceKind::Stylus,
        PointerDeviceKind::InvertedStylus,
        PointerDeviceKind::Trackpad,
        PointerDeviceKind::Unknown,
    ];
    let copied = defaults.clone().drag_devices(all);
    for (expected, behavior) in [
        (0., defaults),
        (80., copied.clone()),
        (80., copied.clone().clone()),
    ] {
        if expected != 0. {
            assert_eq!(behavior.get_drag_devices(), &all);
        }
        let controller = ScrollController::new();
        let mut tree = mount(
            ScrollConfiguration::new(list(&controller))
                .behavior(behavior)
                .into(),
        );
        drag(&mut tree, PointerDeviceKind::Mouse, 90., 10.);
        assert_eq!(controller.offset(), expected);
    }
}

#[test]
fn scroll_behavior_clones_keep_inherited_physics_and_platform_independently() {
    use incular_widgets::Builder;
    use std::{cell::RefCell, rc::Rc};

    let defaults = on(TargetPlatform::Android);
    let default_physics = ScrollPhysics::CLAMPING.range_maintaining();
    let bouncing = ScrollPhysics::CLAMPING.bouncing();
    let captured = Rc::new(RefCell::new(Vec::new()));
    let changed = defaults
        .clone()
        .platform(TargetPlatform::Fuchsia)
        .physics(bouncing);
    let controller = ScrollController::new();
    let inner = list(&controller);
    let wrapper = |behavior, measured: Widget| {
        ScrollConfiguration::new(Builder::new({
            let captured = captured.clone();
            move |context| {
                let inherited = ScrollConfiguration::of(context);
                captured
                    .borrow_mut()
                    .push((inherited.get_platform(), inherited.get_scroll_physics()));
                measured.clone()
            }
        }))
        .behavior(behavior)
    };
    let middle = wrapper(
        changed.clone(),
        wrapper(changed.clone().clone(), inner).into(),
    );
    let mut tree = mount(wrapper(defaults, middle.into()).into());
    assert_eq!(
        captured.borrow().as_slice(),
        &[
            (TargetPlatform::Android, default_physics),
            (TargetPlatform::Fuchsia, bouncing),
            (TargetPlatform::Fuchsia, bouncing)
        ]
    );
    assert_eq!(controller.attached_physics(), bouncing);
    drag(&mut tree, PointerDeviceKind::Touch, 10., 90.);
    assert!(
        controller.offset() < 0.,
        "the inherited bouncing simulation permits overscroll"
    );
}

#[test]
fn scroll_behavior_clones_keep_scrollbar_and_glow_opt_outs() {
    for platform in [
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        let default = on(platform);
        let suppressed = default.clone().scrollbars(false);
        for (expected, behavior) in [
            (true, default),
            (false, suppressed.clone()),
            (false, suppressed.clone().clone()),
        ] {
            let controller = ScrollController::new();
            let mut tree = mount(
                ScrollConfiguration::new(list(&controller))
                    .behavior(behavior)
                    .into(),
            );
            let base = Instant::now();
            tree.pump_scrollbar_fades(base);
            // Raw scrollbars are hidden until a scroll update, regardless
            // of whether the configuration installed their behavior.
            drag(&mut tree, PointerDeviceKind::Touch, 90., 50.);
            assert!(controller.offset() > 0.);
            tree.pump_scrollbar_fades(base + Duration::from_millis(16));
            tree.pump_scrollbar_fades(base + Duration::from_millis(316));
            let bars = tree.scrollbar_diagnostics();
            let geometry = bars.first().expect("the scroll view has thumb geometry");
            assert_eq!(geometry.visible, expected);
            let thumb = geometry.thumb.origin
                + Offset::new(
                    geometry.thumb.size.width * 0.5,
                    geometry.thumb.size.height * 0.5,
                );
            assert_eq!(
                tree.scrollbar_pointer(PointerPhase::Down, thumb),
                expected,
                "{platform:?} visible scrollbar"
            );
            tree.scrollbar_pointer(PointerPhase::Up, thumb);
        }
    }

    let default = on(TargetPlatform::Android);
    let suppressed = default.clone().overscroll(false);
    for (expected, behavior) in [
        (1, default),
        (0, suppressed.clone()),
        (0, suppressed.clone().clone()),
    ] {
        let controller = ScrollController::new();
        let mut tree = mount(
            ScrollConfiguration::new(list(&controller))
                .behavior(behavior)
                .into(),
        );
        assert_eq!(pull_android_edge_and_count_glows(&mut tree), expected);
        assert_eq!(controller.offset(), 0.);
    }
}

#[test]
fn disabling_an_inherited_scrollbar_retires_its_active_drag() {
    for (retire_on_frame, release_first) in [(true, false), (false, false), (false, true)] {
        let controller = ScrollController::new();
        let view = list(&controller);
        let make = |show| {
            Widget::from(
                ScrollConfiguration::new(view.clone())
                    .behavior(on(TargetPlatform::Linux).scrollbars(show)),
            )
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(make(true)).unwrap();
        let limits = Constraints::tight(Size::new(100., 100.));
        tree.layout(limits).unwrap();
        let time = Instant::now();
        tree.pump_scrollbar_fades(time);
        assert!(controller.jump_to(100.));
        tree.pump_scrollbar_fades(time + Duration::from_millis(16));
        tree.pump_scrollbar_fades(time + Duration::from_millis(316));

        let geometry = tree.scrollbar_diagnostics().into_iter().next().unwrap();
        assert!(geometry.visible);
        let thumb = geometry.thumb.origin
            + Offset::new(
                geometry.thumb.size.width * 0.5,
                geometry.thumb.size.height * 0.5,
            );
        let point = thumb + Offset::new(0., 25.);
        assert!(tree.scrollbar_pointer(PointerPhase::Down, thumb));
        assert!(tree.scrollbar_pointer(PointerPhase::Move, point));
        let dragged = controller.offset();
        assert!(dragged > 100.);
        assert!(controller.current_activity_id().is_some());

        tree.update(root, make(false)).unwrap();
        tree.layout(limits).unwrap();
        if retire_on_frame {
            tree.pump_scrollbar_fades(time + Duration::from_millis(332));
            assert!(controller.current_activity_id().is_none());
        }
        assert!(!tree.scrollbar_diagnostics()[0].visible);
        if release_first {
            assert!(!tree.scrollbar_pointer(PointerPhase::Up, point));
        }
        let moved = tree.scrollbar_pointer(PointerPhase::Move, point + Offset::new(0., 35.));
        assert_eq!(
            controller.offset(),
            dragged,
            "a removed thumb must not move the viewport"
        );
        assert!(!moved, "a removed thumb must release pointer input");
        assert!(!tree.scrollbar_pointer(PointerPhase::Up, point));
        assert!(controller.current_activity_id().is_none());

        tree.update(root, make(true)).unwrap();
        tree.layout(limits).unwrap();
        assert!(controller.jump_to(110.));
        tree.pump_scrollbar_fades(time + Duration::from_millis(348));
        tree.pump_scrollbar_fades(time + Duration::from_millis(648));
        let new_thumb = tree.scrollbar_diagnostics()[0].thumb;
        let new_grab =
            new_thumb.origin + Offset::new(new_thumb.size.width * 0.5, new_thumb.size.height * 0.5);
        assert!(tree.scrollbar_pointer(PointerPhase::Down, new_grab));
        assert!(tree.scrollbar_pointer(PointerPhase::Up, new_grab));
        assert!(controller.current_activity_id().is_none());
    }
}
