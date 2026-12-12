//! Mounted ListView lifecycle and geometry from Flutter's viewporting fixtures.
use incular_config::{Constraints, EdgeInsets, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Container, Directionality, ListView, ScrollController, SizedBox, Text, Widget,
};
use std::{cell::RefCell, rc::Rc};

fn scene(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn frame(runtime: &mut Runtime) -> DisplayList {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap()
        .0
}

fn update(runtime: &mut Runtime, widget: Widget) {
    runtime
        .schedule_update(runtime.tree().root().unwrap(), widget)
        .unwrap();
}

fn rows(height: f32, log: &Rc<RefCell<Vec<usize>>>, controller: &ScrollController) -> Widget {
    let log = log.clone();
    ListView::builder_unbounded(move |index| {
        log.borrow_mut().push(index);
        Widget::from(
            SizedBox::new()
                .height(height)
                .width(500.)
                .child(Text::new(index.to_string())),
        )
        .with_key(index as u64)
    })
    .controller(controller.clone())
    .into()
}

#[test]
fn remounting_a_lazy_list_rebuilds_its_visible_and_cached_window() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let controller = ScrollController::new();
    let list = || scene(rows(100., &log, &controller));
    let mut runtime = Runtime::new(list()).unwrap();
    frame(&mut runtime);
    assert_eq!(
        std::mem::take(&mut *log.borrow_mut()),
        (0..9).collect::<Vec<_>>()
    );
    let first = runtime.tree().element_with_key(&0_u64.into()).unwrap();

    update(&mut runtime, scene(Text::new("Not Today")));
    frame(&mut runtime);
    assert!(log.borrow().is_empty());
    assert!(!runtime.tree().element_exists(first));
    assert!(controller.attachment_id().is_none());

    update(&mut runtime, list());
    frame(&mut runtime);
    assert_eq!(
        std::mem::take(&mut *log.borrow_mut()),
        (0..9).collect::<Vec<_>>()
    );
    assert_ne!(runtime.tree().element_with_key(&0_u64.into()), Some(first));
}

#[test]
fn replacing_the_delegate_reinvokes_each_of_the_four_laid_out_builders() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let controller = ScrollController::new();
    let list = || scene(rows(220., &log, &controller));
    let mut runtime = Runtime::new(list()).unwrap();
    for replace in [false, true] {
        if replace {
            update(&mut runtime, list());
        }
        frame(&mut runtime);
        assert_eq!(std::mem::take(&mut *log.borrow_mut()), [0, 1, 2, 3]);
        for i in 0_u64..4 {
            assert!(runtime.tree().element_with_key(&i.into()).is_some());
        }
        assert!(runtime.tree().element_with_key(&4_u64.into()).is_none());
    }
}

#[test]
fn replacing_the_delegate_changes_the_painted_tile_color() {
    const FIRST: Color = Color::rgba(0, 0, 255, 255);
    const SECOND: Color = Color::rgba(0, 255, 0, 255);
    let list = |color| {
        scene(ListView::builder_unbounded(move |index| {
            Widget::box_(Size::new(500., 220.), color).with_key(index as u64)
        }))
    };
    let paints_color = |paint: &DisplayList, expected| {
        paint.expanded().commands().iter().any(
            |command| matches!(command, PaintCommand::Rect { color, .. } if *color == expected),
        )
    };
    let mut runtime = Runtime::new(list(FIRST)).unwrap();
    assert!(paints_color(&frame(&mut runtime), FIRST));
    update(&mut runtime, list(SECOND));
    let paint = frame(&mut runtime);
    assert!(paints_color(&paint, SECOND));
    assert!(!paints_color(&paint, FIRST));
}

#[test]
fn list_padding_tightly_sizes_the_cross_axis_and_places_the_first_child() {
    let list = ListView::builder_unbounded(|index| {
        Widget::from(
            SizedBox::new()
                .width(500.)
                .height(220.)
                .child(Text::new(index.to_string())),
        )
        .with_key(index as u64)
    })
    .padding(EdgeInsets::from_ltrb(7., 3., 5., 11.));
    let mut runtime = Runtime::new(scene(list)).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    assert_eq!(
        tree.element_bounds(tree.element_with_key(&0_u64.into()).unwrap()),
        Some(Rect::from_origin_size(
            Offset::new(7., 3.),
            Size::new(788., 220.)
        ))
    );
}

#[test]
fn an_underfilled_list_has_content_but_no_scroll_range() {
    let controller = ScrollController::new();
    let list =
        ListView::new((0..3_u64).map(|i| Widget::from(Container::new().height(100.)).with_key(i)))
            .add_automatic_keep_alives(false)
            .controller(controller.clone());
    let mut runtime = Runtime::new(scene(list)).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    let viewport = tree.sliver_viewport_diagnostics().expect("retained list");
    assert_eq!(viewport.materialized_range, 0..3);
    assert_eq!(viewport.materialized_item_count, 3);
    assert_eq!(viewport.laid_out_item_indices, [0, 1, 2]);
    assert!(viewport.kept_alive_item_indices.is_empty());
    assert_eq!(viewport.viewport_extent, 600.);
    assert_eq!(viewport.cache_extent, 250.);
    assert_eq!(viewport.scroll_offset, 0.);
    let viewport_owner = tree
        .parent(tree.element_with_key(&0_u64.into()).unwrap())
        .unwrap();
    for index in 0..3_u64 {
        let row = tree.element_with_key(&index.into()).unwrap();
        assert_eq!(tree.parent(row), Some(viewport_owner));
        assert!(tree.render_compositing_layer(row).is_none());
        assert_eq!(
            tree.element_bounds(row),
            Some(Rect::from_origin_size(
                Offset::new(0., index as f32 * 100.),
                Size::new(800., 100.)
            )),
        );
    }
    assert!(tree.element_with_key(&3_u64.into()).is_none());
    assert_eq!(controller.content_extent(), 300.);
    assert_eq!(controller.metrics().viewport_dimension, 600.);
    assert_eq!(controller.metrics().min_scroll_extent, 0.);
    assert_eq!(controller.metrics().max_scroll_extent, 0.);
}

#[test]
fn a_collapsed_or_tiny_first_row_does_not_widen_cold_materialization() {
    for first_height in [0., 0.01] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let built = log.clone();
        let list = ListView::builder_unbounded(move |index| {
            // An exceptionally small leading row must not become the
            // estimate for all other rows before they are measured.
            built.borrow_mut().push(index);
            (index < 32).then(|| {
                Widget::from(SizedBox::new().height(if index == 0 { first_height } else { 100. }))
                    .with_key(index as u64)
            })
        });
        let mut runtime = Runtime::new(scene(list)).unwrap();
        frame(&mut runtime);
        let tree = runtime.tree();
        let row = tree.element_with_key(&1_u64.into()).unwrap();
        let bounds = tree.element_bounds(row).unwrap();
        assert!((bounds.origin.y - first_height).abs() < 0.001);
        assert_eq!(bounds.size.height, 100.);
        assert!(
            log.borrow().len() <= 20,
            "first={first_height} probes={:?}",
            log.borrow()
        );
    }
}

#[test]
fn uniformly_short_rows_fill_the_visible_and_cached_window() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let controller = ScrollController::new();
    let mut runtime = Runtime::new(scene(rows(10., &log, &controller))).unwrap();
    frame(&mut runtime);
    assert_eq!(*log.borrow(), (0..85).collect::<Vec<_>>());
    let tree = runtime.tree();
    assert_eq!(
        tree.element_bounds(tree.element_with_key(&84_u64.into()).unwrap()),
        Some(Rect::from_origin_size(
            Offset::new(0., 840.),
            Size::new(800., 10.)
        ))
    );
}
