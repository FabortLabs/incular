use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_semantics::{SemanticActionKind, SemanticRole, SemanticScrollAxis};
use incular_widgets::{
    ScrollController, TwoDimensionalChildDelegate, TwoDimensionalScrollView,
    TwoDimensionalViewport, Widget,
    internal::{ExplicitSemantics, WidgetTree},
};

#[test]
fn scrollable_grid_exposes_independent_horizontal_and_vertical_semantic_positions() {
    let size = Size::new(800., 600.);
    let delegate = TwoDimensionalChildDelegate::new(6, 6, |cell| {
        let widget = Widget::box_(Size::new(200., 200.), Color::TRANSPARENT);
        Some(if cell.x_index == 0 && cell.y_index == 0 {
            widget.semantics(
                ExplicitSemantics::new(SemanticRole::GenericContainer).label("Cell label"),
            )
        } else {
            widget
        })
    });
    let view = TwoDimensionalScrollView::new(delegate, 200., 200.);
    let mut tree = WidgetTree::new();
    tree.mount(view.into()).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    tree.set_semantics_enabled(true);
    tree.update_semantics();

    let graph = tree.semantics();
    let positions = || {
        graph.iter().filter_map(|(_, node)| {
            node.state
                .scroll_metrics
                .as_ref()
                .map(|metrics| (node, metrics))
        })
    };
    let (horizontal, h) = positions()
        .find(|(_, metrics)| metrics.axis == SemanticScrollAxis::Horizontal)
        .expect("independent horizontal accessibility position");
    let (vertical, v) = positions()
        .find(|(_, metrics)| metrics.axis == SemanticScrollAxis::Vertical)
        .expect("independent vertical accessibility position");
    assert_eq!((h.minimum, h.offset, h.maximum), (0., 0., 400.));
    assert_eq!((v.minimum, v.offset, v.maximum), (0., 0., 600.));
    assert_eq!(vertical.children, [horizontal.id]);
    assert_eq!(
        horizontal.children.as_slice(),
        &[graph
            .iter()
            .find(|(_, node)| node.label.as_deref() == Some("Cell label"))
            .unwrap()
            .0,]
    );
    assert!(horizontal.actions.contains(&SemanticActionKind::ScrollLeft));
    assert!(vertical.actions.contains(&SemanticActionKind::ScrollUp));
    assert_eq!(
        graph
            .iter()
            .filter(|(_, node)| node.label.as_deref() == Some("Cell label"))
            .count(),
        1
    );
}

#[test]
fn a_bare_grid_viewport_does_not_publish_scroll_actions() {
    let delegate = TwoDimensionalChildDelegate::new(6, 6, |_| {
        Some(Widget::box_(Size::new(200., 200.), Color::TRANSPARENT))
    });
    let viewport = TwoDimensionalViewport::new(
        delegate,
        ScrollController::new(),
        ScrollController::new(),
        200.,
        200.,
    );
    let mut tree = WidgetTree::new();
    tree.mount(viewport.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.set_semantics_enabled(true);
    tree.update_semantics();
    assert!(
        tree.semantics()
            .iter()
            .all(|(_, node)| node.state.scroll_metrics.is_none())
    );
}
