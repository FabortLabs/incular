//! Mounted stock TreeSliver controller cases and bulk-toggle event ordering.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Clip, Constraints};
use incular_core::{Color, Size};
use incular_rendering::PaintCommand;
use incular_widgets::{
    CustomScrollView, Directionality, Sliver, TextDirection, TreeSliver, TreeSliverController,
    TreeSliverIndentation, TreeSliverNode, TreeSliverNodeId, Widget, internal::WidgetTree,
};

fn host() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn mount(sliver: TreeSliver<&'static str>) -> WidgetTree {
    let view =
        CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]).clip_behavior(Clip::None);
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, view).into())
        .unwrap();
    tree.layout(host()).unwrap();
    tree
}

struct Fixture {
    tree: WidgetTree,
    controller: TreeSliverController<&'static str>,
    roots: [TreeSliverNodeId; 4],
    first_child: TreeSliverNodeId,
    second_child: TreeSliverNodeId,
    now: Instant,
}

impl Fixture {
    fn new() -> Self {
        let node = TreeSliverNode::new;
        let roots = [
            node("Root 0"),
            node("Root 1")
                .with_children([node("Child 1:0"), node("Child 1:1")])
                .expanded(true),
            node("Root 2").with_children([node("Child 2:0"), node("Child 2:1")]),
            node("Root 3"),
        ];
        let first_child = roots[1].children()[0].id();
        let second_child = roots[2].children()[0].id();
        let ids = roots.each_ref().map(|node| node.id());
        let controller = TreeSliverController::new();
        let tree = mount(TreeSliver::from_nodes(roots.into()).with_controller(controller.clone()));
        Self {
            tree,
            controller,
            roots: ids,
            first_child,
            second_child,
            now: Instant::now(),
        }
    }

    fn settle(&mut self, time: u64) {
        self.tree
            .tick_animations(self.now + Duration::from_millis(time));
        self.tree.layout(host()).unwrap();
        let _ = self.tree.paint();
    }
}

#[test]
fn controller_looks_up_the_same_owned_node() {
    let f = Fixture::new();
    assert_eq!(f.controller.get_node_for(&"Root 0"), Some(f.roots[0]));
}

#[test]
fn controller_reports_parent_expansion_and_unexpanded_leaf() {
    let f = Fixture::new();
    assert!(!f.controller.is_expanded(f.roots[0]));
    assert!(f.controller.is_expanded(f.roots[1]));
}

#[test]
fn controller_reports_active_nodes_separately_from_expansion() {
    let f = Fixture::new();
    assert!(f.controller.is_active(f.roots[0]));
    assert!(f.controller.is_active(f.roots[1]));
    assert!(!f.controller.is_expanded(f.roots[2]));
    assert!(!f.controller.is_active(f.second_child));
}

#[test]
fn toggle_updates_expansion_immediately_but_retires_after_collapse() {
    let mut f = Fixture::new();
    assert!(!f.controller.is_expanded(f.roots[2]));
    assert!(!f.controller.is_active(f.second_child));
    assert!(f.controller.toggle_node_at(f.roots[2], f.now));
    assert!(f.controller.is_expanded(f.roots[2]));
    assert!(f.controller.is_active(f.second_child));

    assert!(f.controller.is_expanded(f.roots[1]));
    assert!(f.controller.is_active(f.first_child));
    assert!(f.controller.toggle_node_at(f.roots[1], f.now));
    assert!(!f.controller.is_expanded(f.roots[1]));
    assert!(f.controller.is_active(f.first_child));
    f.settle(200);
    assert!(!f.controller.is_expanded(f.roots[1]));
    assert!(!f.controller.is_active(f.first_child));
}

#[test]
fn expanding_one_parent_then_collapsing_all_settles_closed() {
    let mut f = Fixture::new();
    assert!(!f.controller.is_expanded(f.roots[2]));
    assert!(!f.controller.is_active(f.second_child));
    assert!(f.controller.expand_node_at(f.roots[2], f.now));
    assert!(f.controller.is_expanded(f.roots[2]));
    assert!(f.controller.is_active(f.second_child));
    assert!(f.controller.is_expanded(f.roots[1]));
    f.controller.collapse_all_at(f.now);
    f.settle(200);
    assert!(!f.controller.is_expanded(f.roots[1]));
    assert!(!f.controller.is_expanded(f.roots[2]));
}

#[test]
fn collapsing_one_parent_then_expanding_all_opens_both() {
    let mut f = Fixture::new();
    assert!(f.controller.is_expanded(f.roots[1]));
    assert!(f.controller.is_active(f.first_child));
    assert!(f.controller.collapse_node_at(f.roots[1], f.now));
    assert!(!f.controller.is_expanded(f.roots[1]));
    assert!(f.controller.is_active(f.first_child));
    f.settle(200);
    assert!(!f.controller.is_active(f.first_child));
    assert!(!f.controller.is_expanded(f.roots[1]));
    assert!(!f.controller.is_expanded(f.roots[2]));
    f.controller
        .expand_all_at(f.now + Duration::from_millis(210));
    assert!(f.controller.is_expanded(f.roots[1]));
    assert!(f.controller.is_expanded(f.roots[2]));
}

#[test]
fn standard_none_and_custom_indentation_have_pinned_extents() {
    assert_eq!(TreeSliverIndentation::Standard.extent(), 10.);
    assert_eq!(TreeSliverIndentation::None.extent(), 0.);
    assert_eq!(TreeSliverIndentation::Fixed(50.).extent(), 50.);
}

#[test]
fn bulk_expand_without_motion_notifies_only_active_parents_in_reverse_order() {
    check_bulk(false);
}

#[test]
fn bulk_toggles_animate_and_notify_the_initially_active_parents_in_reverse_order() {
    check_bulk(true);
}

fn check_bulk(animated: bool) {
    let c = TreeSliverNode::new("C").with_children([TreeSliverNode::new("cl")]);
    let c_id = c.id();
    let a = TreeSliverNode::new("A").with_children([c]);
    let b = TreeSliverNode::new("B").with_children([TreeSliverNode::new("bl")]);
    let (a_id, b_id) = (a.id(), b.id());
    let controller = TreeSliverController::new();
    let observations = Rc::new(RefCell::new(Vec::new()));
    let handle = Rc::new(controller.clone());
    let sliver = TreeSliver::new(vec![a, b], |_, _| {
        Widget::box_(Size::new(250., 40.), Color::WHITE)
    })
    .with_controller(controller.clone())
    .duration(if animated {
        Duration::from_millis(150)
    } else {
        Duration::ZERO
    })
    .on_node_toggle({
        let observations = observations.clone();
        let handle = Rc::downgrade(&handle);
        move |id| {
            let controller = handle.upgrade().unwrap();
            observations.borrow_mut().push((
                id,
                controller.is_expanded(id),
                controller.is_expanded(c_id),
            ));
        }
    });
    let mut tree = mount(sliver);
    let t = Instant::now();
    controller.expand_all_at(t);
    assert_eq!(
        *observations.borrow(),
        [(b_id, true, true), (a_id, true, true)]
    );
    assert!(controller.is_active(c_id));

    tree.tick_animations(t + Duration::from_millis(60));
    tree.layout(host()).unwrap();
    let picture = tree.paint();
    assert_eq!(
        picture
            .commands()
            .iter()
            .filter(|command| matches!(command, PaintCommand::PushClip { .. }))
            .count(),
        if animated { 2 } else { 0 }
    );

    tree.tick_animations(t + Duration::from_millis(160));
    tree.layout(host()).unwrap();
    let settled = controller.revision();
    controller.expand_all_at(t + Duration::from_millis(180));
    assert_eq!(
        controller.revision(),
        settled,
        "a repeat after settlement does no work"
    );
    assert_eq!(observations.borrow().len(), 2);
    if !animated {
        return;
    }

    observations.borrow_mut().clear();
    controller.collapse_all_at(t + Duration::from_millis(200));
    // No animation has finished yet; the nested active branch is still
    // visible while the parent collapses and receives its own callback.
    assert_eq!(
        *observations.borrow(),
        [
            (b_id, false, true),
            (a_id, false, true),
            (c_id, false, false),
        ]
    );
    assert!(controller.is_active(c_id));
    tree.tick_animations(t + Duration::from_millis(400));
    tree.layout(host()).unwrap();
    assert!(!controller.is_active(c_id));
}

#[test]
fn a_callback_can_reverse_its_own_pending_toggle_without_leaving_an_active_child() {
    let child = TreeSliverNode::new("child");
    let child_id = child.id();
    let branch = TreeSliverNode::new("branch").with_children([child]);
    let branch_id = branch.id();
    let stock = TreeSliver::from_nodes(vec![branch]).duration(Duration::ZERO);
    let controller = Rc::new(stock.controller());
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sliver = stock.on_node_toggle({
        let controller = Rc::downgrade(&controller);
        let seen = Rc::clone(&seen);
        move |node| {
            let controller = controller.upgrade().unwrap();
            let expanded = controller.is_expanded(node);
            seen.borrow_mut()
                .push((expanded, controller.active_index_for(child_id)));
            if expanded {
                assert!(controller.collapse_node(node));
            }
        }
    });
    let mut tree = mount(sliver);

    assert!(controller.expand_node(branch_id));
    assert_eq!(*seen.borrow(), [(true, None), (false, None)]);
    assert!(!controller.is_expanded(branch_id));
    assert_eq!(controller.active_index_for(child_id), None);
    tree.layout(host()).unwrap();
    assert_eq!(controller.active_index_for(child_id), None);
}
