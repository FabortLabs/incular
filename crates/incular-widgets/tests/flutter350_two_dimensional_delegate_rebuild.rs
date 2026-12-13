use std::{cell::Cell, rc::Rc};

use incular_config::{Clip, Constraints};
use incular_core::{Color, Size};
use incular_widgets::{
    LayoutBuilder, ScrollController, TwoDimensionalChildDelegate, TwoDimensionalViewport, Widget,
    internal::WidgetTree,
};

type Delegate = TwoDimensionalChildDelegate<Widget>;

fn bounds() -> Constraints {
    Constraints::tight(Size::new(100.0, 100.0))
}

fn box_cell() -> Widget {
    Widget::box_(Size::new(100.0, 100.0), Color::WHITE)
}

fn view(delegate: Delegate, h: &ScrollController, v: &ScrollController, clip: Clip) -> Widget {
    let mut viewport = TwoDimensionalViewport::new(delegate, h.clone(), v.clone(), 100.0, 100.0);
    viewport.set_clip_behavior(clip);
    viewport.into()
}

#[test]
fn builder_hook_reports_rebuild_but_republishing_the_same_source_does_not_rebuild_cells() {
    let calls = Rc::new(Cell::new(0));
    let make = || {
        let calls = calls.clone();
        Delegate::new(1, 1, move |_| {
            calls.set(calls.get() + 1);
            Some(box_cell())
        })
    };
    let first = make();
    assert!(first.should_rebuild(&first));
    let h = ScrollController::new();
    let v = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(view(first.clone(), &h, &v, Clip::HardEdge))
        .unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(calls.get(), 1);

    tree.update(root, view(first.clone(), &h, &v, Clip::AntiAlias))
        .unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(calls.get(), 1);
    let new = make();
    assert!(new.should_rebuild(&first));
    tree.update(root, view(new, &h, &v, Clip::AntiAlias))
        .unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(calls.get(), 2);
}

#[test]
fn list_hook_retains_shared_immutable_rows_and_invalidates_a_new_matrix() {
    let calls = Rc::new(Cell::new(0));
    let leaf: Widget = LayoutBuilder::new({
        let calls = calls.clone();
        move |_, _| {
            calls.set(calls.get() + 1);
            box_cell()
        }
    })
    .into();
    let rows = Rc::new(vec![vec![leaf]]);
    let first = Delegate::from_shared_rows(rows.clone());
    let same_rows = Delegate::from_shared_rows(rows);
    let empty = Delegate::from_rows(vec![]);
    assert!(!first.should_rebuild(&first));
    assert!(!same_rows.should_rebuild(&first));
    assert!(empty.should_rebuild(&first));

    let h = ScrollController::new();
    let v = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = tree.mount(view(first, &h, &v, Clip::HardEdge)).unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(calls.get(), 1);
    let initial = tree.children(root).unwrap()[0];
    tree.update(root, view(same_rows, &h, &v, Clip::AntiAlias))
        .unwrap();
    tree.layout(bounds()).unwrap();
    assert_eq!(tree.children(root).unwrap(), &[initial]);
    assert_eq!(calls.get(), 1);
    tree.update(root, view(empty, &h, &v, Clip::AntiAlias))
        .unwrap();
    tree.layout(bounds()).unwrap();
    assert!(tree.children(root).unwrap().is_empty());
}
