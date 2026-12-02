use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_widgets::{
    ConstraintsTransformBox, LayoutBuilder, PerformanceOverlay, PerformanceOverlayOption, SizedBox,
    internal::{TreeError, WidgetTree},
};

#[test]
fn reversed_width_is_rejected_before_a_layout_callback_reaches_the_child() {
    let calls = Rc::new(Cell::new(0));
    let child = LayoutBuilder::new({
        let calls = calls.clone();
        move |_, _| {
            calls.set(calls.get() + 1);
            SizedBox::square(10.).into()
        }
    });
    let mut tree = WidgetTree::new();
    tree.mount(
        ConstraintsTransformBox::try_new(|_| Constraints::try_new(100., 50., 0., 30.), child)
            .into(),
    )
    .unwrap();
    let error = tree.layout(Constraints::at_most(240., 120.)).unwrap_err();
    assert!(matches!(
        error,
        TreeError::InvalidWidgetConfiguration {
            widget: "ConstraintsTransformBox",
            ..
        }
    ));
    assert!(
        error
            .to_string()
            .contains("transformed constraints are not normalized")
    );
    assert_eq!(calls.get(), 0);
}

#[test]
fn dormant_performance_overlay_has_zero_intrinsic_height_and_no_paint() {
    let mut tree = WidgetTree::new();
    let root = tree.mount(PerformanceOverlay::new().into()).unwrap();
    let render = tree.render_id(root).unwrap();
    assert_eq!(tree.min_intrinsic_height(render, 100.), Some(0.));
    assert_eq!(tree.max_intrinsic_height(render, 100.), Some(0.));
    tree.layout(Constraints::at_most(100., 300.)).unwrap();
    assert_eq!(tree.root_layout_size(), Some(Size::ZERO));
    assert!(!tree.paint().commands().iter().any(|command| {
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
