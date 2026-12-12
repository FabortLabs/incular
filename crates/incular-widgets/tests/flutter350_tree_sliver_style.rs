//! TreeSliver's animation style delivery and row layout.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_animation::{AnimationStyle, Curves};
use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Size};
use incular_widgets::{
    CustomScrollView, Directionality, SizedBox, Sliver, TextDirection, TreeSliver, TreeSliverNode,
    Widget,
    internal::{Key, WidgetTree},
};

fn host() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn view<T: 'static>(sliver: TreeSliver<T>) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        CustomScrollView::new([Box::new(sliver) as Box<dyn Sliver>]).clip_behavior(Clip::None),
    )
    .into()
}

#[test]
fn default_disabled_and_custom_animation_styles_reach_the_mounted_row_builder() {
    let branch = TreeSliverNode::new("Root 1")
        .with_children([
            TreeSliverNode::new("Child 1:0"),
            TreeSliverNode::new("Child 1:1"),
        ])
        .expanded(true);
    let roots = vec![
        TreeSliverNode::new("Root 0"),
        branch,
        TreeSliverNode::new("Root 3"),
    ];
    let captured = Rc::new(RefCell::new(None));
    let sliver = TreeSliver::from_nodes(roots).with_styled_row_builder({
        let captured = captured.clone();
        move |_, _, style| {
            *captured.borrow_mut() = Some(style.clone());
            SizedBox::new()
        }
    });
    let mut tree = WidgetTree::new();
    let root = tree.mount(view(sliver.clone())).unwrap();
    tree.layout(host()).unwrap();
    let expected = AnimationStyle::new()
        .curve(Curves::LINEAR)
        .duration(Duration::from_millis(150));
    assert_eq!(captured.borrow().as_ref(), Some(&expected));

    let disabled = AnimationStyle::NO_ANIMATION;
    tree.update(
        root,
        view(sliver.clone().toggle_animation_style(disabled.clone())),
    )
    .unwrap();
    tree.layout(host()).unwrap();
    assert_eq!(captured.borrow().as_ref(), Some(&disabled));

    let custom = AnimationStyle::new()
        .curve(Curves::EASE_IN)
        .duration(Duration::from_millis(200));
    tree.update(root, view(sliver.toggle_animation_style(custom.clone())))
        .unwrap();
    tree.layout(host()).unwrap();
    assert_eq!(captured.borrow().as_ref(), Some(&custom));
}

#[test]
fn explicit_row_extent_and_indentation_position_the_nested_child() {
    let root = TreeSliverNode::new(0_u64)
        .with_children([TreeSliverNode::new(1_u64)])
        .expanded(true);
    let sliver = TreeSliver::new(vec![root], |node, _| {
        Widget::from(SizedBox::new()).with_key(*node.content())
    })
    .indent(20.)
    .row_extent_builder(|_| 20.);
    let mut tree = WidgetTree::new();
    tree.mount(view(sliver)).unwrap();
    tree.layout(host()).unwrap();
    let child = tree.element_with_key(&Key::from(1_u64)).unwrap();
    assert_eq!(
        tree.element_bounds(child).unwrap().origin,
        Offset::new(20., 20.)
    );
}

#[test]
fn bounce_in_collapse_uses_the_styled_curve_and_duration() {
    let node = TreeSliverNode::new;
    let second = node("Second")
        .with_children([node("alpha"), node("beta"), node("kappa")])
        .expanded(true);
    let branch = second.id();
    let sliver = TreeSliver::new(vec![node("First"), second, node("Third")], |node, _| {
        Widget::box_(Size::new(250., 40.), Color::WHITE).with_key(*node.content())
    })
    .toggle_animation_style(
        AnimationStyle::new()
            .curve(Curves::BOUNCE_IN)
            .duration(Duration::from_millis(500)),
    );
    let controller = sliver.controller();
    let mut tree = WidgetTree::new();
    tree.mount(view(sliver)).unwrap();
    tree.layout(host()).unwrap();
    let t = Instant::now();
    assert!(controller.collapse_node_at(branch, t));
    let measure = |tree: &WidgetTree| {
        ["alpha", "beta", "kappa"].map(|key| {
            let row = tree.element_with_key(&Key::from(key)).unwrap();
            tree.element_bounds(row).unwrap().origin.y.floor()
        })
    };
    for (elapsed, expected) in [(200, [-30., 10., 50.]), (400, [-33., 7., 47.])] {
        tree.tick_animations(t + Duration::from_millis(elapsed));
        tree.layout(host()).unwrap();
        assert_eq!(measure(&tree), expected, "{elapsed} ms");
    }
    tree.tick_animations(t + Duration::from_millis(520));
    tree.layout(host()).unwrap();
    assert!(tree.element_with_key(&Key::from("alpha")).is_none());
}

fn branch_clip_tops(index: usize) -> Vec<f32> {
    let first = TreeSliverNode::new("First").with_children([
        TreeSliverNode::new("First:0"),
        TreeSliverNode::new("First:1"),
    ]);
    let second = TreeSliverNode::new("Second").with_children([
        TreeSliverNode::new("Second:0"),
        TreeSliverNode::new("Second:1"),
    ]);
    let id = [first.id(), second.id()][index];
    let sliver = TreeSliver::from_nodes(vec![first, second])
        .row_extent_builder(|_| 40.)
        .toggle_animation_style(
            AnimationStyle::new()
                .curve(Curves::LINEAR)
                .duration(Duration::from_secs(1)),
        );
    let controller = sliver.controller();
    let mut tree = WidgetTree::new();
    tree.mount(view(sliver)).unwrap();
    tree.layout(host()).unwrap();
    let start = Instant::now();
    assert!(controller.expand_node_at(id, start));
    tree.tick_animations(start + Duration::from_millis(500));
    tree.layout(host()).unwrap();
    tree.paint()
        .commands()
        .iter()
        .filter_map(|command| match command {
            incular_rendering::PaintCommand::PushClip { rect } => Some(rect.origin.y),
            _ => None,
        })
        .collect()
}

#[test]
fn the_first_nodes_animation_clips_at_its_trailing_edge() {
    let tops = branch_clip_tops(0);
    assert!(tops.contains(&40.), "{tops:?}");
    assert!(!tops.contains(&0.));
}

#[test]
fn the_second_nodes_animation_clips_at_its_trailing_edge() {
    let tops = branch_clip_tops(1);
    assert!(tops.contains(&80.), "{tops:?}");
    assert!(!tops.contains(&0.));
}
