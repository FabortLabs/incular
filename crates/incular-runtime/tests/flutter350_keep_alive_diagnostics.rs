//! The labelled live and parked children in Flutter keep_alive_test.dart:196.
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Directionality, KeepAlive, ListView, Placeholder, ScrollController, Semantics,
    SliverChildListDelegate, Widget, internal::Key,
};

fn row(index: usize, keep: bool) -> Widget {
    let item = Widget::from(Semantics::new(Placeholder::new()).label(format!("row {index}")))
        .with_key(Key::Value(index as u64));
    KeepAlive::new(keep, item).into()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn diagnostics_separate_laid_out_indices_from_kept_alive_indices() {
    let controller = ScrollController::new();
    let children = SliverChildListDelegate::new((0..100).map(|index| row(index, false)))
        .add_automatic_keep_alives(false)
        .add_repaint_boundaries(false)
        .add_semantic_indexes(false);
    let viewport = ListView::custom(children)
        .controller(controller.clone())
        .item_extent(400.)
        .cache_extent(250.)
        .add_automatic_keep_alives(false);
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, viewport).into()).unwrap();
    runtime.set_platform_semantics_enabled(true);
    frame(&mut runtime);
    let diagnostics = runtime.tree().sliver_viewport_diagnostics().unwrap();
    assert_eq!(diagnostics.laid_out_item_indices, [0, 1, 2]);
    assert!(diagnostics.kept_alive_item_indices.is_empty());

    let row_0 = runtime.tree().element_with_key(&Key::Value(0)).unwrap();
    runtime.schedule_update(row_0, row(0, true)).unwrap();
    frame(&mut runtime);
    assert!(controller.jump_to(1_000.));
    frame(&mut runtime);
    let row_3 = runtime.tree().element_with_key(&Key::Value(3)).unwrap();
    runtime.schedule_update(row_3, row(3, true)).unwrap();
    frame(&mut runtime);
    assert!(controller.jump_to(2_000.));
    frame(&mut runtime);

    let diagnostics = runtime.tree().sliver_viewport_diagnostics().unwrap();
    assert_eq!(diagnostics.logical_item_count, 100);
    assert_eq!(diagnostics.scroll_offset, 2_000.);
    assert_eq!(diagnostics.laid_out_item_indices, [4, 5, 6, 7]);
    assert_eq!(diagnostics.kept_alive_item_indices, [0, 3]);
    assert_eq!(diagnostics.materialized_item_count, 6);
    assert_eq!(runtime.tree().element_with_key(&Key::Value(0)), Some(row_0));
    assert_eq!(runtime.tree().element_with_key(&Key::Value(3)), Some(row_3));
    assert!(
        !runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| { matches!(node.label.as_deref(), Some("row 0" | "row 3")) })
    );

    runtime.schedule_update(row_0, row(0, false)).unwrap();
    frame(&mut runtime);
    let after = runtime.tree().sliver_viewport_diagnostics().unwrap();
    assert_eq!(after.laid_out_item_indices, [4, 5, 6, 7]);
    assert_eq!(after.kept_alive_item_indices, [3]);
    assert!(!runtime.tree().element_exists(row_0));
}
