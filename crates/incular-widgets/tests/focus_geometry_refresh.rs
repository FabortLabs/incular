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
