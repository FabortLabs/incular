//! TreeSliver metadata, controller lookup, rebuilds and pointer-driven collapse.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_animation::{AnimationStyle, Curve};
use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Column, CustomScrollView, Directionality, Expanded, GestureDetector, HitTestBehavior,
    RawPointerEvent, Sliver, TreeSliver, TreeSliverController, TreeSliverNode, Widget,
    internal::ElementId,
};

const ROW_EXTENT: f32 = 40.;

fn row(name: &str) -> Widget {
    Widget::box_(Size::new(40., ROW_EXTENT), Color::WHITE).with_key(name)
}

fn view(sliver: TreeSliver<&'static str>) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]),
    )
    .into()
}

fn frame(runtime: &mut Runtime, at: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), at)
        .unwrap();
}

fn element(runtime: &Runtime, key: &str) -> Option<ElementId> {
    runtime.tree().element_with_key(&key.into())
}

fn tap(runtime: &mut Runtime, element: ElementId, at: Instant) {
    let bounds = runtime.tree().element_bounds(element).unwrap();
    let pos = bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
    for (phase, time, buttons) in [
        (PointerPhase::Down, at, PRIMARY_POINTER_BUTTON),
        (PointerPhase::Up, at + Duration::from_millis(1), 0),
    ] {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            1,
            PointerDeviceKind::Touch,
            buttons,
            pos,
            phase,
            time,
        ));
    }
}

#[test]
fn node_descriptions_distinguish_unassigned_depth_from_root_depth() {
    let child = TreeSliverNode::new("child");
    let child_id = child.id();
    let root = TreeSliverNode::new("parent")
        .with_children([child])
        .expanded(true);
    let id = root.id();
    assert_eq!(root.content(), &"parent");
    assert!(root.is_expanded());
    assert_eq!(root.children()[0].content(), &"child");
    assert!(root.children()[0].children().is_empty());
    assert!(!root.children()[0].is_expanded());
    assert_eq!((root.assigned_depth(), root.parent_id()), (None, None));
    assert_eq!(
        (
            root.children()[0].assigned_depth(),
            root.children()[0].parent_id()
        ),
        (None, None)
    );
    assert_eq!(
        root.to_string(),
        "TreeSliverNode: parent, depth: null, parent, expanded: true"
    );
    assert_eq!(
        root.children()[0].to_string(),
        "TreeSliverNode: child, depth: null, leaf"
    );

    let sliver = TreeSliver::new(vec![root], |node, _| row(node.content()));
    let controller = sliver.controller();
    let mut runtime = Runtime::new(view(sliver)).unwrap();
    frame(&mut runtime, Instant::now());
    assert!(element(&runtime, "parent").is_some() && element(&runtime, "child").is_some());
    controller
        .with_node(id, |node| {
            assert_eq!((node.assigned_depth(), node.parent_id()), (Some(0), None));
            assert_eq!(node.children()[0].id(), child_id);
            assert_eq!(
                node.to_string(),
                "TreeSliverNode: parent, depth: root, parent, expanded: true"
            );
        })
        .unwrap();
    controller
        .with_node(child_id, |node| {
            assert_eq!(
                (node.assigned_depth(), node.parent_id()),
                (Some(1), Some(id))
            );
            assert_eq!(node.to_string(), "TreeSliverNode: child, depth: 1, leaf");
        })
        .unwrap();
}

#[test]
fn matching_content_prefers_the_shallowest_node_then_sibling_order() {
    let nested = TreeSliverNode::new("same");
    let nested_id = nested.id();
    let shallow = TreeSliverNode::new("same");
    let shallow_id = shallow.id();
    let later = TreeSliverNode::new("same");
    let tree = TreeSliver::new(
        vec![
            TreeSliverNode::new("parent").with_children([nested]),
            shallow,
            later,
        ],
        |_, _| Widget::box_(Size::new(100., 40.), Color::WHITE),
    );
    let controller = tree.controller();
    let mut runtime = Runtime::new(view(tree)).unwrap();
    frame(&mut runtime, Instant::now());
    assert_eq!(controller.get_node_for(&"same"), Some(shallow_id));
    assert!(!controller.is_active(nested_id));
    assert_eq!(
        controller.with_node(nested_id, TreeSliverNode::assigned_depth),
        Some(None)
    );
}

fn insertion_roots() -> Vec<TreeSliverNode<&'static str>> {
    let node = TreeSliverNode::new;
    vec![
        node("Root 0"),
        node("Root 1")
            .with_children([node("Child 1:0"), node("Child 1:1")])
            .expanded(true),
        node("Root 2").with_children([node("Child 2:0"), node("Child 2:1")]),
        node("Root 3"),
    ]
}

#[test]
fn adding_a_root_or_nested_child_through_a_parent_rebuild_keeps_other_rows() {
    for nested in [false, true] {
        let revision = Rc::new(Cell::new(0));
        let roots = insertion_roots();
        let label = if nested { "Added child" } else { "Added root" };
        let addition = TreeSliverNode::new(label);
        let addition_id = addition.id();
        let parent_id = roots[1].id();
        let controller = TreeSliverController::new();
        let app = Widget::stateful_builder(revision.clone(), {
            let revision = revision.clone();
            let controller = controller.clone();
            move |_| {
                let mut next = roots.clone();
                if revision.get() > 0 {
                    if nested {
                        next[1].add_child(addition.clone());
                    } else {
                        next.push(addition.clone());
                    }
                }
                let list = TreeSliver::new(next, |node, _| row(node.content()))
                    .with_controller(controller.clone());
                let insert = GestureDetector::new(row("add"))
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap({
                        let revision = revision.clone();
                        move || revision.set(1)
                    });
                Column::new([Widget::from(insert), Expanded::new(view(list)).into()]).into()
            }
        });
        let mut runtime = Runtime::new(app).unwrap();
        let start = Instant::now();
        frame(&mut runtime, start);
        let original = [
            "Root 0",
            "Root 1",
            "Child 1:0",
            "Child 1:1",
            "Root 2",
            "Root 3",
        ]
        .map(|key| (key, element(&runtime, key).unwrap()));
        assert!(
            element(&runtime, "Child 2:0").is_none() && element(&runtime, "Child 2:1").is_none()
        );
        assert!(element(&runtime, label).is_none());
        let button = element(&runtime, "add").unwrap();
        tap(&mut runtime, button, start + Duration::from_millis(10));
        frame(&mut runtime, start + Duration::from_millis(16));
        for (key, retained) in original {
            assert_eq!(element(&runtime, key), Some(retained), "retained row {key}");
        }
        assert!(
            element(&runtime, "Child 2:0").is_none() && element(&runtime, "Child 2:1").is_none()
        );
        let added = element(&runtime, label).unwrap();
        let bounds = runtime.tree().element_bounds(added).unwrap();
        assert_eq!(bounds.origin.x, if nested { 10. } else { 0. });
        assert_eq!(controller.get_node_for(&label), Some(addition_id));
        assert_eq!(
            controller.with_node(addition_id, |node| (
                node.assigned_depth(),
                node.parent_id()
            )),
            Some(if nested {
                (Some(1), Some(parent_id))
            } else {
                (Some(0), None)
            }),
        );
    }
}

#[test]
fn touching_a_branch_hides_all_its_rows_immediately_or_after_the_transition() {
    for animated in [false, true] {
        let start = Instant::now();
        let stamp = Rc::new(Cell::new(start));
        let node = TreeSliverNode::new;
        let uno = node("uno");
        let uno_id = uno.id();
        let alpha = node("alpha")
            .with_children([uno, node("dos"), node("tres")])
            .expanded(animated);
        let alpha_id = alpha.id();
        let branch = node("Second")
            .with_children([alpha, node("beta"), node("kappa")])
            .expanded(animated);
        let side = node("Third")
            .with_children([node("gamma"), node("delta"), node("epsilon")])
            .expanded(true);
        let roots = if animated {
            vec![branch]
        } else {
            vec![node("First"), branch, side, node("Fourth")]
        };
        let controller = TreeSliverController::new();
        let sliver = TreeSliver::new(roots, {
            let stamp = stamp.clone();
            let controller = controller.clone();
            move |node, _| {
                let id = node.id();
                GestureDetector::new(row(node.content()))
                    .behavior(HitTestBehavior::Translucent)
                    .on_tap({
                        let stamp = stamp.clone();
                        let controller = controller.clone();
                        move || {
                            controller.toggle_node_at(id, stamp.get());
                        }
                    })
            }
        })
        .with_controller(controller.clone())
        .toggle_animation_style(AnimationStyle::new().curve(Curve::EaseInOut).duration(
            if animated {
                Duration::from_millis(200)
            } else {
                Duration::ZERO
            },
        ));
        let mut runtime = Runtime::new(view(sliver)).unwrap();
        frame(&mut runtime, start);
        let press = |runtime: &mut Runtime, key, at| {
            stamp.set(at);
            let clicked = element(runtime, key).unwrap();
            tap(runtime, clicked, at);
            frame(runtime, at + Duration::from_millis(2));
        };

        if !animated {
            assert!(element(&runtime, "alpha").is_none());
            assert!(element(&runtime, "gamma").is_some());
            press(&mut runtime, "Second", start + Duration::from_millis(10));
            assert!(element(&runtime, "alpha").is_some());
            press(&mut runtime, "alpha", start + Duration::from_millis(20));
        }
        assert!(
            ["uno", "dos", "tres"]
                .into_iter()
                .all(|label| element(&runtime, label).is_some())
        );
        let collapse = start + Duration::from_millis(40);
        press(&mut runtime, "alpha", collapse);
        assert!(!controller.is_expanded(alpha_id));
        if animated {
            frame(&mut runtime, collapse + Duration::from_millis(100));
            assert!(
                ["uno", "dos", "tres"]
                    .into_iter()
                    .all(|label| element(&runtime, label).is_some())
            );
            frame(&mut runtime, collapse + Duration::from_millis(200));
            // Flutter's interpolation reaches its endpoint at 200 ms but
            // reports completion only once elapsed time exceeds it.
            assert!(controller.is_active(uno_id));
            frame(&mut runtime, collapse + Duration::from_micros(200_001));
        }
        assert!(!controller.is_active(uno_id));
        assert!(
            ["uno", "dos", "tres"]
                .into_iter()
                .all(|label| element(&runtime, label).is_none())
        );
        assert!(element(&runtime, "alpha").is_some());
        assert!(element(&runtime, "beta").is_some());
    }
}
