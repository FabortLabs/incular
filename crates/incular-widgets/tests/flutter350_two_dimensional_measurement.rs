use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_widgets::{
    Column, Directionality, Row, ScrollController, TwoDimensionalChildDelegate,
    TwoDimensionalViewport, Widget, internal::WidgetTree,
};

fn grid() -> (Widget, Rc<Cell<usize>>, ScrollController, ScrollController) {
    let calls = Rc::new(Cell::new(0));
    let data = TwoDimensionalChildDelegate::new(3, 3, {
        let calls = calls.clone();
        move |_| {
            calls.set(calls.get() + 1);
            Some(Widget::box_(Size::new(200.0, 200.0), Color::WHITE))
        }
    });
    let h = ScrollController::new();
    let v = ScrollController::new();
    (
        TwoDimensionalViewport::new(data, h.clone(), v.clone(), 200.0, 200.0).into(),
        calls,
        h,
        v,
    )
}

#[test]
fn row_and_column_cannot_give_the_grid_an_unbounded_axis() {
    for unbounded_width in [false, true] {
        let (widget, calls, h, v) = grid();
        let compose = if unbounded_width {
            Widget::from(Row::new(vec![widget]))
        } else {
            Widget::from(Column::new(vec![widget]))
        };
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(TextDirection::Ltr, compose).into())
            .unwrap();
        let error = tree
            .layout(Constraints::tight(Size::new(800.0, 600.0)))
            .unwrap_err();
        assert!(error.to_string().contains("unbounded"));
        assert_eq!(calls.get(), 0);
        assert!(!h.has_clients() && !v.has_clients());
    }
}

#[test]
fn dry_grid_layout_uses_finite_maxima_without_building_or_publishing() {
    let (widget, calls, h, v) = grid();
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget).unwrap();
    let render = tree.render_id(root).unwrap();
    assert_eq!(tree.dry_layout_size(render, Constraints::unbounded()), None);
    for (constraints, axes) in [
        (Constraints::unbounded(), "width and height"),
        (Constraints::tight_for(Some(800.0), None), "height"),
        (Constraints::tight_for(None, Some(600.0)), "width"),
    ] {
        let error = tree.try_dry_layout_size(render, constraints).unwrap_err();
        assert!(error.to_string().contains(&format!("unbounded {axes}")));
    }
    assert_eq!(
        tree.dry_layout_size(render, Constraints::loose(Size::new(310.0, 170.0))),
        Some(Size::new(310.0, 170.0))
    );
    assert_eq!(calls.get(), 0);
    assert!(!h.has_clients() && !v.has_clients());
    assert_eq!(tree.element_layout_size(root), None);

    tree.layout(Constraints::tight(Size::new(800.0, 600.0)))
        .unwrap();
    assert!(calls.get() > 0);
    let built = calls.get();
    assert_eq!(
        tree.dry_layout_size(render, Constraints::loose(Size::new(300.0, 250.0))),
        Some(Size::new(300.0, 250.0))
    );
    assert_eq!(calls.get(), built);
    assert_eq!(
        tree.element_layout_size(root),
        Some(Size::new(800.0, 600.0))
    );
}

#[test]
fn all_four_checked_intrinsic_queries_report_lazy_grid_limitation() {
    let (widget, calls, _, _) = grid();
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget).unwrap();
    tree.layout(Constraints::tight(Size::new(800.0, 600.0)))
        .unwrap();
    let render = tree.render_id(root).unwrap();
    let before = calls.get();
    for result in [
        tree.try_min_intrinsic_width(render, 100.0),
        tree.try_max_intrinsic_width(render, 100.0),
        tree.try_min_intrinsic_height(render, 100.0),
        tree.try_max_intrinsic_height(render, 100.0),
    ] {
        let error = result.unwrap_err();
        assert!(
            error
                .to_string()
                .contains("does not support returning intrinsic dimensions")
        );
    }
    assert_eq!(calls.get(), before);
}
