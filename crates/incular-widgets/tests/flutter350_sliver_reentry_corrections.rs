//! Flutter 3.50 `sliver_list_test.dart` re-entry case: a list whose rows
//! above the retained window changed size keeps its retained origin, and
//! scrolling back to the start lands exactly at zero without leaving a
//! residual scroll correction.

use incular_config::Constraints;
use incular_core::Size;
use incular_scroll::ScrollController;
use incular_widgets::internal::{Key, WidgetTree};
use incular_widgets::{ListView, SizedBox, Widget};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

/// Five keyed 400 px rows, the first `first` px tall instead.
fn list(controller: &ScrollController, first: f32) -> Widget {
    let rows = (0..5).map(|index| {
        let height = if index == 0 { first } else { 400. };
        Widget::from(SizedBox::new().width(100.).height(height)).with_key(index as u64)
    });
    ListView::new(rows).controller(controller.clone()).into()
}

fn top(tree: &WidgetTree, key: u64) -> f32 {
    let id = tree.element_with_key(&Key::Value(key)).unwrap();
    tree.element_bounds(id).unwrap().origin.y
}

/// Scrolls to row 2, shrinks row 0 by `shrink` while it is off screen, and
/// returns the tree with row 2 still at its retained origin.
fn scrolled_past_a_resized_first_row(shrink: f32) -> (WidgetTree, ScrollController) {
    let controller = ScrollController::new();
    let mut tree = WidgetTree::new();
    tree.mount(list(&controller, 400.)).unwrap();
    let bounds = Constraints::tight(VIEW);
    tree.layout(bounds).unwrap();
    assert_eq!(top(&tree, 0), 0.);

    assert!(controller.jump_to(900.));
    tree.layout(bounds).unwrap();
    assert!(tree.element_with_key(&Key::Value(0)).is_none());
    tree.update(tree.root().unwrap(), list(&controller, 400. - shrink))
        .unwrap();
    tree.layout(bounds).unwrap();
    // The retained row keeps its physical origin: the declared change
    // above it becomes a bias rather than a jump.
    assert!((top(&tree, 2) - -100.).abs() < 1e-4, "{}", top(&tree, 2));
    (tree, controller)
}

#[test]
fn a_positive_origin_perturbation_does_not_emit_zero_on_reentry() {
    let (mut tree, controller) = scrolled_past_a_resized_first_row(0.001);
    assert!(controller.jump_to(0.));
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(controller.offset(), 0.);
    assert!(top(&tree, 0).abs() < 1e-6, "{}", top(&tree, 0));
    assert!((top(&tree, 1) - 399.999).abs() < 1e-3);
}
