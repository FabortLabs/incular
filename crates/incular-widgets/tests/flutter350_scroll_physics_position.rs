use std::time::{Duration, Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_scroll::{
    FlingSimulation, FlingSimulationKind, ScrollController, ScrollDecelerationRate, ScrollMetrics,
    ScrollPhysics,
};
use incular_widgets::{
    Directionality, ListView, NestedScrollView, Scrollable, ShowOnScreen, Sliver,
    SliverToBoxAdapter, Widget,
    internal::{ElementId, WidgetTree},
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(WINDOW)).unwrap();
}

fn mount(widget: impl Into<Widget>) -> (WidgetTree, ElementId) {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Directionality::new(TextDirection::Ltr, widget).into())
        .unwrap();
    layout(&mut tree);
    (tree, root)
}

#[test]
fn page_physics_flings_take_nested_header_and_body_without_invalid_metrics() {
    let outer = ScrollController::new();
    let inner = ScrollController::new().with_nested_scope_participation(true);
    let header = Box::new(SliverToBoxAdapter::new(Widget::box_(
        Size::new(800., 300.),
        Color::rgba(0, 0, 255, 255),
    ))) as Box<dyn Sliver>;
    let rows = (0..100).map(|_| Widget::box_(Size::new(800., 14.), Color::WHITE));
    let body = ListView::new(rows.collect::<Vec<_>>()).controller(inner.clone());
    let (mut tree, _) = mount(
        NestedScrollView::new([header], body)
            .controller(outer.clone())
            .physics(ScrollPhysics::CLAMPING.page()),
    );
    assert_eq!((outer.offset(), inner.offset()), (0., 0.));
    assert_eq!(outer.max_offset(), 300.);
    let start = Instant::now();
    for i in 0..=51u64 {
        let phase = if i == 0 {
            PointerPhase::Down
        } else if i == 51 {
            PointerPhase::Up
        } else {
            PointerPhase::Move
        };
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                phase,
                pointer: 1,
                position: Offset::new(400., 335. - 6. * i.min(50) as f32),
                time: start + Duration::from_micros(i * 600),
            },
        );
        if i == 27 {
            layout(&mut tree);
        }
    }
    for i in 0..120 {
        let now = start + Duration::from_millis(32 + i * 16);
        let active = tree.pump_scroll_flings(now, false);
        layout(&mut tree);
        assert!((0. ..=outer.max_offset()).contains(&outer.offset()));
        assert!((0. ..=inner.max_offset()).contains(&inner.offset()));
        if !active {
            break;
        }
        assert_ne!(i, 119, "the fling should settle");
    }
    assert_eq!(outer.offset(), 300.);
    assert!(inner.offset() > 0.);
}

fn configured_list(controller: &ScrollController, physics: ScrollPhysics) -> ListView {
    let rows = (0..10).map(|_| Widget::box_(Size::new(800., 140.), Color::WHITE));
    ListView::new(rows.collect::<Vec<_>>())
        .controller(controller.clone())
        .physics(physics)
}

fn update(
    tree: &mut WidgetTree,
    root: ElementId,
    controller: &ScrollController,
    physics: ScrollPhysics,
) {
    tree.update(
        root,
        Directionality::new(TextDirection::Ltr, configured_list(controller, physics)).into(),
    )
    .unwrap();
    layout(tree);
}

fn slow_factory(metrics: ScrollMetrics, velocity: f32) -> Option<FlingSimulation> {
    ScrollPhysics::clamping().ballistic_simulation(
        metrics.pixels,
        velocity,
        metrics.min_scroll_extent,
        metrics.max_scroll_extent,
    )
}

fn stop_factory(_metrics: ScrollMetrics, _velocity: f32) -> Option<FlingSimulation> {
    None
}

#[test]
fn replacing_custom_release_policy_recreates_the_position_with_its_pixels() {
    // Flutter's scroll_physics_test.dart :439.
    let controller = ScrollController::new();
    let first_policy = ScrollPhysics::CLAMPING.with_ballistic_factory(slow_factory);
    let new_policy = ScrollPhysics::CLAMPING.with_ballistic_factory(stop_factory);
    let (mut tree, root) = mount(configured_list(&controller, first_policy));
    let lease = controller.attachment_id();
    let first_position = controller.position_id();
    assert!(lease.is_some() && first_position.is_some());
    assert!(controller.jump_to(100.));
    layout(&mut tree);

    update(&mut tree, root, &controller, first_policy);
    assert!(!controller.attached_physics().should_update(&first_policy));
    assert_eq!(controller.position_id(), first_position);
    assert_eq!(controller.attachment_id(), lease);
    let metrics = controller.metrics();
    let ballistic = controller
        .attached_physics()
        .release_for_metrics(metrics, 800.);
    assert!(ballistic.unwrap().x(0.1) > metrics.pixels);

    update(&mut tree, root, &controller, new_policy);
    assert!(controller.attached_physics().should_update(&first_policy));
    assert!(
        controller
            .attached_physics()
            .release_for_metrics(controller.metrics(), 800.)
            .is_none()
    );
    assert_ne!(controller.position_id(), first_position);
    // The viewport's lease, which in-flight gestures key on, carries over.
    assert_eq!(controller.attachment_id(), lease);
    assert_eq!(controller.offset(), 100.);
}

#[test]
fn changing_bounce_rate_recreates_the_position_with_its_pixels() {
    // Flutter's scroll_physics_test.dart :479.
    let controller = ScrollController::new();
    let normal = ScrollPhysics::BOUNCING;
    let fast = ScrollPhysics::CLAMPING.bouncing_with(ScrollDecelerationRate::Fast);
    let (mut tree, root) = mount(configured_list(&controller, normal));
    let lease = controller.attachment_id();
    assert!(lease.is_some());
    assert!(controller.jump_to(100.));
    layout(&mut tree);
    let first_position = controller.position_id();

    update(&mut tree, root, &controller, normal);
    assert_eq!(controller.position_id(), first_position);
    let original = controller.attached_physics();
    assert!(!original.should_update(&normal));
    assert_eq!(original.deceleration_rate(), ScrollDecelerationRate::Normal);
    let before = original
        .release_for_metrics(controller.metrics(), 800.)
        .unwrap();

    update(&mut tree, root, &controller, fast);
    let changed = controller.attached_physics();
    assert!(changed.should_update(&normal));
    assert_eq!(changed.deceleration_rate(), ScrollDecelerationRate::Fast);
    let after = changed
        .release_for_metrics(controller.metrics(), 800.)
        .unwrap();
    assert!(
        after.x(0.1) < before.x(0.1),
        "fast physics decelerates more rapidly"
    );
    assert_ne!(controller.position_id(), first_position);
    assert_eq!(controller.attachment_id(), lease);
    assert_eq!(controller.offset(), 100.);
}

#[test]
fn layered_clamping_stops_a_real_touch_drag_without_bounce() {
    let controller = ScrollController::new();
    let policy = ScrollPhysics::CLAMPING.apply_to(ScrollPhysics::BOUNCING);
    let (mut tree, _) = mount(configured_list(&controller, policy));
    let edge = controller.max_offset();
    assert!(controller.jump_to(edge - 5.));
    layout(&mut tree);

    let start = Instant::now();
    for (index, (phase, y)) in [
        (PointerPhase::Down, 320.),
        (PointerPhase::Move, 290.),
        (PointerPhase::Move, 260.),
        (PointerPhase::Move, 230.),
        (PointerPhase::Up, 230.),
    ]
    .into_iter()
    .enumerate()
    {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                phase,
                pointer: 41,
                position: Offset::new(400., y),
                time: start + Duration::from_millis(index as u64 * 80),
            },
        );
        if index == 3 {
            assert_eq!(controller.offset(), edge);
        }
    }
    layout(&mut tree);
    assert_eq!(controller.offset(), edge);
    tree.verify_invariants().unwrap();
}

#[test]
fn mounted_list_blocks_selection_edge_scroll_without_taking_page_release() {
    for (policy, blocks_selection) in [
        (ScrollPhysics::CLAMPING, false),
        (ScrollPhysics::CLAMPING.apply_to(ScrollPhysics::PAGE), true),
    ] {
        let controller = ScrollController::new();
        let rows: Vec<_> = (0..10_u64)
            .map(|index| Widget::box_(Size::new(800., 140.), Color::WHITE).with_key(index + 1))
            .collect();
        let (mut tree, _) = mount(
            ListView::new(rows)
                .controller(controller.clone())
                .physics(policy),
        );
        assert!(controller.jump_to(35.));
        layout(&mut tree);
        let anchor = tree.element_with_key(&1_u64.into()).unwrap();
        let down = Offset::new(400., 50.);
        let selection = tree.selection_edge_scroll_owner(anchor, down);
        assert_eq!(selection.is_none(), blocks_selection);
        if let Some((owner, scroll)) = selection {
            let (delta, _) = tree
                .selection_edge_scroll_geometry(owner, &scroll, Offset::new(400., 609.))
                .unwrap();
            assert_eq!(delta, 9.);
        }
        let release = controller
            .attached_physics()
            .release_for_metrics(controller.metrics(), 300.)
            .unwrap();
        assert_eq!(release.kind(), FlingSimulationKind::Clamping);
        tree.verify_invariants().unwrap();
    }
}

#[test]
fn mounted_clamping_can_reveal_a_clipped_row_despite_inherited_no_touch() {
    for (policy, reveal_count, offset) in [
        (
            ScrollPhysics::CLAMPING.apply_to(ScrollPhysics::NEVER_SCROLLABLE),
            1,
            0.,
        ),
        (
            ScrollPhysics::NEVER_SCROLLABLE.apply_to(ScrollPhysics::CLAMPING),
            0,
            35.,
        ),
    ] {
        let controller = ScrollController::new();
        let rows: Vec<_> = (0..10_u64)
            .map(|index| Widget::box_(Size::new(800., 140.), Color::WHITE).with_key(index + 1))
            .collect();
        let (mut tree, _) = mount(
            ListView::new(rows)
                .controller(controller.clone())
                .physics(policy),
        );
        assert!(controller.jump_to(35.));
        layout(&mut tree);
        let anchor = tree.element_with_key(&1_u64.into()).unwrap();
        assert!(
            !controller
                .attached_physics()
                .should_accept_user_offset(35., 0., 800.)
        );
        assert_eq!(
            Scrollable::show_on_screen(&tree, anchor, ShowOnScreen::default()),
            reveal_count
        );
        assert_eq!(controller.offset(), offset);
        tree.verify_invariants().unwrap();
    }
}

fn linear_release(metrics: ScrollMetrics, velocity: f32) -> Option<FlingSimulation> {
    Some(FlingSimulation::curved(
        metrics.pixels,
        metrics.pixels + velocity,
        1.,
        incular_animation::Curves::LINEAR,
    ))
}

fn defer_at_sample(velocity: f32, metrics: ScrollMetrics, _: f32) -> bool {
    metrics.pixels == 100. && velocity == 40.
}

#[test]
fn composed_parent_hooks_run_on_the_mounted_position_and_keep_local_precedence() {
    use incular_scroll::ActivityOrigin;
    let parent = ScrollPhysics::CLAMPING
        .with_ballistic_factory(linear_release)
        .with_deferred_loading_heuristic(defer_at_sample);
    let controller = ScrollController::new().with_initial_scroll_offset(100.);
    let nested = ScrollPhysics::ALWAYS_SCROLLABLE
        .apply_to(ScrollPhysics::NEVER_SCROLLABLE)
        .apply_to(parent);
    let (mut tree, root) = mount(configured_list(&controller, nested));
    let lease = controller.attachment_id().unwrap();
    assert_eq!(controller.offset(), 100.);
    let activity = controller.start_owned_activity(ActivityOrigin::Animation);
    for wrapper in [
        ScrollPhysics::ALWAYS_SCROLLABLE,
        ScrollPhysics::NEVER_SCROLLABLE,
        ScrollPhysics::ALWAYS_SCROLLABLE.range_maintaining(),
        ScrollPhysics::ALWAYS_SCROLLABLE.apply_to(ScrollPhysics::NEVER_SCROLLABLE),
    ] {
        update(&mut tree, root, &controller, wrapper.apply_to(parent));
        assert_eq!(controller.attachment_id(), Some(lease));
        let simulation = controller
            .attached_physics()
            .release_for_metrics(controller.metrics(), 40.)
            .unwrap();
        for (seconds, pixels) in [(0., 100.), (0.25, 110.), (1., 140.)] {
            assert_eq!(simulation.x(seconds), pixels);
        }
        assert!(activity.set_velocity(40.));
        assert!(controller.recommend_deferred_loading(800.));
        assert!(activity.set_velocity(5000.));
        assert!(!controller.recommend_deferred_loading(800.));
    }
    update(
        &mut tree,
        root,
        &controller,
        ScrollPhysics::CLAMPING.apply_to(parent),
    );
    let clamping = controller.attached_physics();
    assert_eq!(
        clamping
            .release_for_metrics(controller.metrics(), 40.)
            .unwrap()
            .kind(),
        FlingSimulationKind::Clamping,
    );
    assert!(activity.set_velocity(40.));
    assert!(controller.recommend_deferred_loading(800.));
    assert_eq!(
        ScrollPhysics::ALWAYS_SCROLLABLE
            .with_ballistic_factory(stop_factory)
            .apply_to(parent)
            .release_for_metrics(controller.metrics(), 40.),
        None,
    );
    assert_eq!(
        ScrollPhysics::ALWAYS_SCROLLABLE
            .resolve_with_ambient(|| parent)
            .release_for_metrics(controller.metrics(), 40.)
            .unwrap()
            .x(0.25),
        110.,
    );
    update(
        &mut tree,
        root,
        &controller,
        ScrollPhysics::ALWAYS_SCROLLABLE
            .with_deferred_loading_heuristic(|_, _, _| false)
            .apply_to(parent),
    );
    assert!(!controller.recommend_deferred_loading(800.));
    assert_eq!(controller.attachment_id(), Some(lease));
}

fn fixed_release(metrics: ScrollMetrics, _: f32) -> Option<FlingSimulation> {
    Some(FlingSimulation::curved(
        metrics.pixels,
        metrics.pixels + 200.,
        1.,
        incular_animation::Curves::LINEAR,
    ))
}

#[test]
fn release_after_a_real_touch_drag_uses_the_composed_parent_factory() {
    for (factory, advances) in [
        (
            fixed_release as incular_scroll::ScrollBallisticFactory,
            true,
        ),
        (stop_factory, false),
    ] {
        let controller = ScrollController::new().with_initial_scroll_offset(100.);
        let physics = ScrollPhysics::ALWAYS_SCROLLABLE
            .apply_to(ScrollPhysics::CLAMPING.with_ballistic_factory(factory));
        let (mut tree, _) = mount(configured_list(&controller, physics));
        let now = Instant::now();
        let release_at = now + Duration::from_millis(64);
        for (phase, millis, y) in [
            (PointerPhase::Down, 0, 320.),
            (PointerPhase::Move, 16, 290.),
            (PointerPhase::Move, 32, 260.),
            (PointerPhase::Move, 48, 230.),
            (PointerPhase::Up, 64, 230.),
        ] {
            tree.dispatch_pointer_gesture_in_window(
                0,
                1,
                PointerDeviceKind::Touch,
                PointerEvent {
                    phase,
                    pointer: 45,
                    position: Offset::new(400., y),
                    time: now + Duration::from_millis(millis),
                },
            );
        }
        let released = controller.offset();
        assert!(released > 100. && released < 300.);
        assert_eq!(tree.pump_scroll_flings(release_at, false), advances);
        tree.pump_scroll_flings(release_at + Duration::from_millis(250), false);
        layout(&mut tree);
        assert_eq!(
            controller.offset(),
            released + if advances { 50. } else { 0. }
        );
        tree.verify_invariants().unwrap();
    }
}

#[test]
fn replacing_a_mounted_physics_parent_recreates_the_position_and_its_drag_boundaries() {
    // Flutter's scroll_physics_test.dart :538.
    use incular_widgets::ScrollConfiguration;

    let controller = ScrollController::new();
    let scene = |parent| {
        ScrollConfiguration::new(configured_list(
            &controller,
            ScrollPhysics::ALWAYS_SCROLLABLE.apply_to(parent),
        ))
        .physics(ScrollPhysics::BOUNCING)
    };
    let (mut tree, root) = mount(scene(ScrollPhysics::CLAMPING));
    let attachment = controller.attachment_id().unwrap();
    let first_position = controller.position_id();
    let end = controller.max_offset();
    let drag = |tree: &mut WidgetTree, pointer| {
        assert!(controller.jump_to(end - 5.));
        layout(tree);
        let start = Instant::now();
        let send = |tree: &mut WidgetTree, phase, y, millis| {
            tree.dispatch_pointer_gesture_in_window(
                0,
                1,
                PointerDeviceKind::Touch,
                PointerEvent {
                    phase,
                    pointer,
                    position: Offset::new(400., y),
                    time: start + Duration::from_millis(millis),
                },
            );
        };
        send(tree, PointerPhase::Down, 340., 0);
        for (index, y) in [310., 280., 250.].into_iter().enumerate() {
            send(tree, PointerPhase::Move, y, (index as u64 + 1) * 80);
            layout(tree);
        }
        let held = controller.offset();
        send(tree, PointerPhase::Up, 250., 500);
        layout(tree);
        held
    };
    assert_eq!(drag(&mut tree, 61), end);
    assert_eq!(controller.offset(), end);

    tree.update(
        root,
        Directionality::new(TextDirection::Ltr, scene(ScrollPhysics::ALWAYS_SCROLLABLE)).into(),
    )
    .unwrap();
    layout(&mut tree);
    assert_eq!(controller.offset(), end);
    assert_eq!(controller.max_offset(), end);
    assert_eq!(controller.attachment_id(), Some(attachment));
    assert_ne!(controller.position_id(), first_position);
    assert!(drag(&mut tree, 62) > end);
    tree.verify_invariants().unwrap();
}
