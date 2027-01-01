use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_widgets::{
    Focus, FocusNode, OverlayPortal, Padding, Transform, TransientRole, Widget,
    internal::WidgetTree,
};
use std::time::Instant;

#[test]
fn rotated_overlay_focus_geometry_tracks_anchor_without_remounting() {
    let node = FocusNode::new();
    let popup = Widget::from(Transform::rotation(
        0.2,
        Focus::new(Widget::box_(Size::new(30., 40.), Color::WHITE)).node(node.clone()),
    ));
    let portal = |inset| {
        Widget::from(Padding::all(
            inset,
            OverlayPortal::new(Widget::box_(Size::new(20., 10.), Color::WHITE))
                .overlay_child(popup.clone())
                .role(TransientRole::Menu)
                .show(true),
        ))
    };
    let view = Constraints::loose(Size::new(200., 160.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(portal(8.)).unwrap();
    tree.layout(view).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let focus = tree.focusable_elements();
    assert_eq!(focus.len(), 1);
    let rect = node.rect();
    let bounds = node.bounds();
    assert!(bounds.size.width > rect.size.width);

    tree.update(root, portal(24.)).unwrap();
    tree.layout(view).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    assert_eq!(tree.focusable_elements(), focus);
    for delta in [
        node.rect().origin.x - rect.origin.x,
        node.rect().origin.y - rect.origin.y,
        node.bounds().origin.x - bounds.origin.x,
        node.bounds().origin.y - bounds.origin.y,
    ] {
        assert!((delta - 16.).abs() < 0.0001, "origin moved by {delta}");
    }
    assert!((node.rect().size.width - rect.size.width).abs() < 0.0001);
    assert!((node.bounds().size.width - bounds.size.width).abs() < 0.0001);
}

#[test]
fn focus_geometry_follows_wheel_projection_when_the_same_row_moves() {
    use incular_widgets::{ListWheelScrollView, ScrollController, WheelChildDelegate};

    let nodes: Vec<_> = (0..16).map(|_| FocusNode::new()).collect();
    let children: Vec<Widget> = nodes
        .iter()
        .map(|node| {
            Focus::new(Widget::box_(Size::new(80., 20.), Color::WHITE))
                .node(node.clone())
                .into()
        })
        .collect();
    let scroll = ScrollController::new();
    let wheel =
        ListWheelScrollView::new(scroll.clone(), 20., WheelChildDelegate::children(children));
    let mut tree = WidgetTree::new();
    tree.mount(wheel.into()).unwrap();
    let view = Constraints::tight(Size::new(160., 100.));
    tree.layout(view).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let before = nodes[1].bounds();
    assert!(before.size.height > 0.);
    scroll.jump_to(20.);
    tree.layout(view).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let after = nodes[1].bounds();
    assert!(after.size.height > before.size.height);
    assert!(after.origin.y < before.origin.y);
}

#[test]
fn targets_that_share_ancestors_lie_where_each_lies_alone() {
    use incular_core::Matrix4;
    use incular_widgets::{
        Column, Directionality, Row, ScrollController, SingleChildScrollView, TextDirection,
    };

    const TARGETS: usize = 7;
    // The rectangles of the targets that `is_target` picks.
    let rects = |is_target: &dyn Fn(usize) -> bool| {
        let nodes: Vec<_> = (0..TARGETS).map(|_| FocusNode::new()).collect();
        let target = |index: usize, child: Widget| -> Widget {
            if is_target(index) {
                Focus::new(child).node(nodes[index].clone()).into()
            } else {
                child
            }
        };
        let cell = |index| target(index, Widget::box_(Size::new(30., 20.), Color::WHITE));
        let mut perspective = *Matrix4::IDENTITY.columns();
        perspective[7] = 0.001;
        let page = Column::new([
            cell(0),
            Transform::rotation(0.3, Row::new([cell(1), Padding::all(3., cell(2)).into()])).into(),
            // Nothing below a projection has an affine transform.
            Transform::from_matrix4(
                Matrix4::from_columns(perspective),
                Row::new([cell(3), cell(4)]),
            )
            .unwrap()
            .into(),
            // A target that holds another one.
            target(5, Padding::all(5., Column::new([cell(6)])).into()),
            Widget::box_(Size::new(30., 400.), Color::WHITE),
        ]);
        let scroll = ScrollController::new();
        let mut tree = WidgetTree::new();
        let page = SingleChildScrollView::new(page).controller(scroll.clone());
        tree.mount(Directionality::new(TextDirection::Ltr, page).into())
            .unwrap();
        let view = Constraints::tight(Size::new(200., 160.));
        tree.layout(view).unwrap();
        scroll.jump_to(13.);
        tree.layout(view).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        nodes
            .iter()
            .map(|node| (node.rect(), node.bounds()))
            .collect::<Vec<_>>()
    };
    let together = rects(&|_| true);
    for (target, lies) in together.iter().enumerate() {
        assert!(lies.1.size.width > 0., "target {target}");
        assert_eq!(*lies, rects(&|index| index == target)[target]);
    }
}
