use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_widgets::{
    ConstraintsTransformBox, LayoutBuilder, PerformanceOverlay, PerformanceOverlayOption, SizedBox,
    Widget,
    internal::{TreeError, WidgetTree},
};

#[test]
fn reversed_width_is_rejected_before_a_layout_callback_reaches_the_child() {
    use ConstraintsTransformBox as Transformed;
    let calls = Rc::new(RefCell::new(Vec::new()));
    let child = Widget::from(LayoutBuilder::new({
        let calls = calls.clone();
        move |_, constraints| {
            calls.borrow_mut().push(constraints);
            SizedBox::square(10.).into()
        }
    }))
    .with_key("constrained child");
    let reversed_width = |_| Constraints::try_new(100., 50., 0., 30.);
    let declared_at = line!() + 1;
    let invalid = Transformed::try_new(reversed_width, child.clone());
    let mut tree = WidgetTree::new();
    let root = tree.mount(invalid.into()).unwrap();
    let render = tree.render_id(root);
    let ancestor_bounds = Constraints::at_most(240., 120.);
    let error = tree.layout(ancestor_bounds).unwrap_err();
    assert!(matches!(
        error.cause(),
        TreeError::InvalidWidgetConfiguration {
            widget: "ConstraintsTransformBox",
            ..
        }
    ));
    let message = error.to_string();
    assert!(message.contains("transformed constraints are not normalized"));
    assert!(message.contains(&format!("incoming bounds: {ancestor_bounds:?}")));
    if cfg!(debug_assertions) {
        assert!(
            message.contains(&format!("{}:{declared_at}:", file!())),
            "{message}"
        );
    }
    assert!(calls.borrow().is_empty());

    let valid = Constraints::tight(Size::new(32., 16.));
    tree.update(root, Transformed::try_new(move |_| Ok(valid), child).into())
        .unwrap();
    tree.layout(ancestor_bounds).unwrap();
    assert_eq!(tree.render_id(root), render);
    assert_eq!(calls.borrow().as_slice(), [valid]);
    assert_eq!(tree.root_layout_size(), Some(Size::new(32., 16.)));
    tree.verify_invariants().unwrap();
}

#[test]
fn performance_overlay_without_options_has_zero_intrinsic_height_and_no_paint() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(PerformanceOverlay::new().into()).unwrap();
    let render = tree.render_id(root).unwrap();
    assert_eq!(tree.min_intrinsic_height(render, 100.), Some(0.));
    assert_eq!(tree.max_intrinsic_height(render, 100.), Some(0.));
    tree.layout(Constraints::at_most(100., 300.)).unwrap();
    assert_eq!(tree.root_layout_size(), Some(Size::new(100., 0.)));
    assert!(!tree.paint().expanded().commands().iter().any(|command| {
        matches!(command, incular_rendering::PaintCommand::Rect { color, .. } if *color != Color::TRANSPARENT)
    }));
}

#[test]
fn selected_overlay_layout_counts_one_row_per_category_not_one_per_bit() {
    use PerformanceOverlayOption::{
        DisplayEngineStatistics as Engine, DisplayRasterizerStatistics as Raster,
        VisualizeEngineStatistics as EngineGraph, VisualizeRasterizerStatistics as RasterGraph,
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(PerformanceOverlay::with_options_mask(0).into())
        .unwrap();
    let render = tree.render_id(root).unwrap();
    let cases = [
        (0, 0.),
        (Engine.mask(), 80.),
        (Raster.mask(), 80.),
        (Engine.mask() | Raster.mask(), 160.),
        (EngineGraph.mask(), 80.),
        (RasterGraph.mask(), 80.),
        (Engine.mask() | EngineGraph.mask(), 80.),
        (Raster.mask() | RasterGraph.mask(), 80.),
        (
            Engine.mask() | EngineGraph.mask() | Raster.mask() | RasterGraph.mask(),
            160.,
        ),
        (1 << 31, 0.),
    ];
    for (mask, height) in cases {
        tree.update(root, PerformanceOverlay::with_options_mask(mask).into())
            .unwrap();
        assert_eq!(tree.render_id(root), Some(render));
        assert_eq!(tree.min_intrinsic_height(render, 100.), Some(height));
        assert_eq!(tree.max_intrinsic_height(render, 100.), Some(height));
        tree.layout(Constraints::at_most(100., 300.)).unwrap();
        assert_eq!(tree.root_layout_size(), Some(Size::new(100., height)));
        assert!(
            !tree
                .try_paint()
                .unwrap()
                .commands()
                .iter()
                .any(|command| matches!(command, incular_rendering::PaintCommand::Rect { .. }))
        );
    }
}
