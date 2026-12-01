use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_scroll::{ScrollController, ScrollDelta, ScrollDriveDelegate, ScrollPhysics};
use incular_semantics::{SemanticAction, SemanticActionKind, SemanticNode};
use incular_text::{TextStyle, register_application_font_as};
use incular_widgets::{
    Directionality, ListView, RawPointerEvent, ScrollBehavior, ScrollConfiguration, SizedBox, Text,
    Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn scene(child: impl Into<Widget>) -> Runtime {
    Runtime::new(
        Directionality::new(
            TextDirection::Ltr,
            ScrollConfiguration::new(child)
                .behavior(ScrollBehavior::new().platform(TargetPlatform::Android)),
        )
        .into(),
    )
    .unwrap()
}

fn numbered_list() -> Option<Runtime> {
    const FAMILY: &str = "FlutterTest scrollable semantics motion";
    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")?;
    register_application_font_as(FAMILY, std::fs::read(font).unwrap());
    Some(scene(ListView::new((0..80).map(|i| {
        Text::new(i.to_string()).style(TextStyle::default().font_family(FAMILY))
    }))))
}

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime.run_frame_at(Constraints::tight(VIEW), now).unwrap();
}

fn touch(runtime: &mut Runtime, now: Instant, phase: PointerPhase, dy: f32) {
    let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
        1,
        0,
        PointerDeviceKind::Touch,
        if phase == PointerPhase::Up {
            0
        } else {
            PRIMARY_POINTER_BUTTON
        },
        Offset::new(400., 300. + dy),
        phase,
        now,
    ));
}

fn fling(runtime: &mut Runtime, now: Instant, dy: f32) -> Instant {
    touch(runtime, now, PointerPhase::Down, 0.);
    // Match WidgetTester's 51 samples at 4 ms intervals for a 200 px
    // gesture at 1,000 px/s; flush accumulated moves every 20 ms.
    for i in 0..=50 {
        let stamp = now + Duration::from_millis(i * 4);
        touch(runtime, stamp, PointerPhase::Move, (i as f32 / 50.) * dy);
        if (i + 1) % 5 == 0 {
            frame(runtime, stamp + Duration::from_millis(4));
        }
    }
    let up = now + Duration::from_millis(204);
    touch(runtime, up, PointerPhase::Up, dy);
    frame(runtime, up);
    let settled = up + Duration::from_secs(5);
    frame(runtime, settled);
    settled
}

fn scroll_node(runtime: &Runtime) -> &SemanticNode {
    let mut candidates = runtime
        .tree()
        .semantics()
        .iter()
        .map(|(_, node)| node)
        .filter(|node| node.state.scroll_metrics.is_some());
    let node = candidates
        .next()
        .expect("one node reports viewport metrics");
    assert!(candidates.next().is_none());
    node
}

fn actions(runtime: &Runtime, up: bool, down: bool) {
    let node = scroll_node(runtime);
    assert!(node.state.has_implicit_scrolling);
    assert!(node.actions.contains(&SemanticActionKind::ScrollToOffset));
    assert_eq!(node.actions.contains(&SemanticActionKind::ScrollUp), up);
    assert_eq!(node.actions.contains(&SemanticActionKind::ScrollDown), down);
    for action in [
        SemanticActionKind::ScrollLeft,
        SemanticActionKind::ScrollRight,
    ] {
        assert!(!node.actions.contains(&action));
    }
}

struct DeferredDimensions {
    exposed: Cell<bool>,
}

impl ScrollDriveDelegate for DeferredDimensions {
    fn exposes_content_dimensions(&self) -> bool {
        self.exposed.get()
    }

    fn apply_user_drag(
        &self,
        controller: &ScrollController,
        physics: ScrollPhysics,
        delta: f32,
    ) -> ScrollDelta {
        controller.apply_physics(physics, delta)
    }
}

#[test]
fn implicit_scroll_and_direction_survive_a_position_deferring_dimensions() {
    let delegate = Rc::new(DeferredDimensions {
        exposed: Cell::new(false),
    });
    let controller = ScrollController::new();
    controller.set_drive_delegate(Some(delegate.clone()));
    assert!(!controller.has_content_dimensions());
    let mut runtime = scene(
        ListView::new((0..60).map(|i| Text::new(i.to_string())))
            .item_extent(40.)
            .controller(controller.clone()),
    );
    let _semantics = runtime.ensure_semantics();
    let time = Instant::now();
    frame(&mut runtime, time);
    assert!(controller.has_clients());
    assert!(!controller.has_content_dimensions());
    assert_eq!(controller.max_offset(), 1800.);
    let mut implicit = runtime
        .tree()
        .semantics()
        .iter()
        .map(|(_, node)| node)
        .filter(|node| node.state.has_implicit_scrolling);
    let before = implicit.next().expect("implicit scroll semantics retained");
    assert!(implicit.next().is_none());
    drop(implicit);
    let id = before.id;
    assert!(before.state.scroll_metrics.is_none());
    assert!(before.actions.contains(&SemanticActionKind::ScrollUp));
    assert!(!before.actions.contains(&SemanticActionKind::ScrollToOffset));
    let request = SemanticAction::ScrollToOffset { x: 123., y: 60. };
    assert!(!runtime.dispatch_semantic_action(id, request.clone()));
    assert_eq!(controller.offset(), 0.);

    delegate.exposed.set(true);
    assert!(controller.has_content_dimensions());
    controller.jump_to(40.);
    frame(&mut runtime, time + Duration::from_millis(16));
    let after = scroll_node(&runtime);
    assert_eq!(after.id, id);
    assert!(after.state.has_implicit_scrolling);
    assert!(after.actions.contains(&SemanticActionKind::ScrollUp));
    assert!(after.actions.contains(&SemanticActionKind::ScrollToOffset));
    let metrics = after.state.scroll_metrics.unwrap();
    assert_eq!(
        (metrics.offset, metrics.minimum, metrics.maximum),
        (40., 0., 1800.)
    );
    assert!(runtime.dispatch_semantic_action(id, request.clone()));
    assert_eq!(controller.offset(), 60.);

    // A stale action sent by the host must not change the position even
    // before the retained node has had a chance to remove its old action.
    delegate.exposed.set(false);
    assert!(
        !runtime.dispatch_semantic_action(id, SemanticAction::ScrollToOffset { x: 0., y: 80. })
    );
    assert_eq!(controller.offset(), 60.);
    let scroll = runtime.tree().element_for_semantic_node(id).unwrap();
    assert!(runtime.mark_needs_semantics_update(scroll));
    frame(&mut runtime, time + Duration::from_millis(32));
    let deferred = runtime.tree().semantics().node(id).unwrap();
    assert!(deferred.state.has_implicit_scrolling);
    assert!(deferred.state.scroll_metrics.is_none());
    assert!(
        !deferred
            .actions
            .contains(&SemanticActionKind::ScrollToOffset)
    );
}

#[test]
fn accessibility_scroll_actions_follow_both_edges_during_repeated_touch_flings() {
    let Some(mut runtime) = numbered_list() else {
        return;
    };
    let mut time = Instant::now();
    frame(&mut runtime, time);
    let id = scroll_node(&runtime).id;
    actions(&runtime, true, false);
    for (dy, times, up, down) in [
        (-200., 1, true, true),
        (200., 2, true, false),
        (-200., 5, false, true),
        (200., 1, true, true),
    ] {
        for _ in 0..times {
            time = fling(&mut runtime, time + Duration::from_millis(20), dy);
        }
        actions(&runtime, up, down);
        assert_eq!(scroll_node(&runtime).id, id);
    }
}

#[test]
fn accessibility_reports_the_exact_settled_touch_fling_position_and_range() {
    let Some(mut runtime) = numbered_list() else {
        return;
    };
    let time = Instant::now();
    frame(&mut runtime, time);
    let assert_progress = |runtime: &Runtime, position, up, down| {
        actions(runtime, up, down);
        let metric = scroll_node(runtime).state.scroll_metrics.unwrap();
        assert_eq!(metric.minimum, 0.);
        assert_eq!(metric.maximum, 520.);
        assert_eq!((metric.offset * 10.).round() / 10., position);
    };
    assert_progress(&runtime, 0., true, false);
    let time = fling(&mut runtime, time + Duration::from_millis(20), -200.);
    assert_progress(&runtime, 394.3, true, true);
    fling(&mut runtime, time + Duration::from_millis(20), -200.);
    assert_progress(&runtime, 520., false, true);
}

#[test]
fn scrolling_publishes_semantics_while_the_first_touch_is_still_down() {
    let mut runtime = scene(ListView::new((0..80).map(|i| {
        SizedBox::new()
            .height(40.)
            .child(Text::new(format!("Item {i}")))
    })));
    let time = Instant::now();
    frame(&mut runtime, time);
    touch(
        &mut runtime,
        time + Duration::from_millis(10),
        PointerPhase::Down,
        0.,
    );
    touch(
        &mut runtime,
        time + Duration::from_millis(30),
        PointerPhase::Move,
        -40.,
    );
    frame(&mut runtime, time + Duration::from_millis(40));
    for i in 1..=3 {
        let label = format!("Item {i}");
        let found =
            runtime.tree().semantics().iter().any(|(_, node)| {
                node.label.as_deref() == Some(label.as_str()) && !node.state.hidden
            });
        assert!(found, "mid-drag missing {label}");
    }
}

#[test]
fn a_list_recreates_the_same_semantics_after_disable_and_reenable() {
    let mut runtime = scene(ListView::new((0..40).map(|i| {
        SizedBox::new()
            .height(400.)
            .child(Text::new(format!("item {i}")))
    })));
    runtime.tree_mut().set_semantics_enabled(false);
    let mut time = Instant::now();
    let mut previous = None;
    for enabled in [false, true, false, true] {
        runtime.tree_mut().set_semantics_enabled(enabled);
        frame(&mut runtime, time);
        time += Duration::from_millis(16);
        let tree = runtime.tree().semantics();
        if !enabled {
            assert_eq!(tree.iter().count(), 0);
            assert!(tree.roots().is_empty());
            continue;
        }
        let [outer] = tree.roots() else {
            panic!("expected one viewport boundary")
        };
        let outer = tree.node(*outer).unwrap();
        assert!(outer.label.is_none());
        assert!(outer.actions.is_empty());
        assert!(!outer.state.has_implicit_scrolling);
        let pane = scroll_node(&runtime);
        assert_eq!(outer.children, [pane.id]);
        actions(&runtime, true, false);
        let children = pane
            .children
            .iter()
            .map(|id| {
                let node = tree.node(*id).unwrap();
                assert!(node.children.is_empty());
                (node.label.as_deref(), node.state.hidden)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            children,
            [
                (Some("item 0"), false),
                (Some("item 1"), false),
                (Some("item 2"), true)
            ]
        );
        for child in &pane.children[..2] {
            assert_eq!(
                tree.node(*child).unwrap().state.text_direction,
                Some(TextDirection::Ltr)
            );
        }
        if let Some(ids) = previous {
            assert_ne!(
                pane.children, ids,
                "removed semantics are rebuilt on reenable"
            );
        }
        previous = Some(pane.children.clone());
    }
}

#[test]
fn open_list_keeps_infinite_semantic_extent_through_two_touch_flings() {
    use std::{cell::Cell, rc::Rc};

    use incular_core::DragStartBehavior;
    use incular_scroll::ScrollController;

    let highest_built = Rc::new(Cell::new(0));
    let controller = ScrollController::new();
    let mut runtime = scene(
        ListView::builder_unbounded({
            let highest_built = highest_built.clone();
            move |index| {
                highest_built.set(highest_built.get().max(index));
                Text::new(format!("entry {index}"))
            }
        })
        .item_extent(20.)
        .drag_start_behavior(DragStartBehavior::Down)
        .controller(controller.clone()),
    );
    let time = Instant::now();
    frame(&mut runtime, time);
    let id = scroll_node(&runtime).id;
    let assert_progress = |runtime: &Runtime, position, down| {
        actions(runtime, true, down);
        let node = scroll_node(runtime);
        assert_eq!(node.id, id);
        let metric = node.state.scroll_metrics.unwrap();
        assert_eq!(metric.minimum, 0.);
        assert_eq!(metric.maximum, f64::INFINITY);
        assert_eq!((metric.offset * 10.).round() / 10., position);
        assert_eq!(controller.metrics().max_scroll_extent, f32::INFINITY);
    };
    assert_progress(&runtime, 0., false);
    let time = fling(&mut runtime, time + Duration::from_millis(20), -200.);
    assert_progress(&runtime, 394.3, true);
    fling(&mut runtime, time + Duration::from_millis(20), -200.);
    assert_progress(&runtime, 788.6, true);
    assert!(highest_built.get() < 100, "open extent eagerly built rows");
}

#[test]
fn an_open_list_publishes_a_finite_semantic_extent_once_its_end_is_found() {
    use incular_scroll::ScrollController;

    let controller = ScrollController::new();
    let mut runtime = scene(
        ListView::builder_unbounded(|index| {
            (index < 60).then(|| Text::new(format!("entry {index}")))
        })
        .item_extent(20.)
        .controller(controller.clone()),
    );
    let time = Instant::now();
    frame(&mut runtime, time);
    let first = scroll_node(&runtime);
    assert_eq!(first.state.scroll_metrics.unwrap().maximum, f64::INFINITY);
    let id = first.id;

    assert!(controller.jump_to(600.));
    frame(&mut runtime, time + Duration::from_millis(16));
    let end = scroll_node(&runtime);
    assert_eq!(end.id, id);
    let metrics = end.state.scroll_metrics.unwrap();
    assert_eq!(
        (metrics.minimum, metrics.maximum, metrics.offset),
        (0., 600., 600.)
    );
    actions(&runtime, false, true);
}
