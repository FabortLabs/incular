//! Selection notifications and live retained render/element projection.
use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_runtime::{FlutterInspectorSelection, InspectorSelectionRuntimeMismatch, Runtime};
use incular_widgets::{Builder, Column, Directionality, Text, Widget, internal::ElementId};

fn scene(include_a: bool) -> Widget {
    let mut children = Vec::new();
    if include_a {
        children.push(
            Widget::from(Builder::new(|_| Widget::from(Text::new("a")).with_key("a")))
                .with_key("logical a"),
        );
    }
    children.push(Widget::from(Text::new("b")).with_key("b"));
    Directionality::new(TextDirection::Ltr, Column::new(children)).into()
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

fn mounted() -> Runtime {
    let mut runtime = Runtime::new(scene(true)).unwrap();
    frame(&mut runtime);
    runtime
}

fn element(runtime: &Runtime, key: &str) -> ElementId {
    runtime.tree().element_with_key(&key.into()).unwrap()
}

#[test]
fn each_candidate_or_selection_change_notifies_once_in_the_same_turn() {
    let runtime = mounted();
    let a = element(&runtime, "a");
    let b = element(&runtime, "b");
    let logical_a = element(&runtime, "logical a");
    let a_render = runtime.tree().render_id(a).unwrap();
    let b_render = runtime.tree().render_id(b).unwrap();
    let mut selection = FlutterInspectorSelection::new(&runtime);
    let observed = Rc::new(Cell::new(0));
    let listener = selection.add_listener({
        let observed = observed.clone();
        move || observed.set(observed.get() + 1)
    });

    selection
        .set_candidates(&runtime, vec![a_render, b_render])
        .unwrap();
    assert_eq!(selection.current_render(&runtime), Some(a_render));
    assert_eq!(selection.current_element(&runtime), Some(a));
    assert_eq!(observed.get(), 1);
    selection.set_index(&runtime, 1).unwrap();
    assert_eq!(selection.current_render(&runtime), Some(b_render));
    assert_eq!(selection.current_element(&runtime), Some(b));
    assert_eq!(observed.get(), 2);
    selection.clear();
    assert!(selection.candidates().is_empty());
    assert_eq!(selection.current_render(&runtime), None);
    assert_eq!(selection.current_element(&runtime), None);
    assert_eq!(observed.get(), 3);

    assert!(
        selection
            .set_current_render(&runtime, Some(a_render))
            .unwrap()
    );
    assert_eq!(selection.current_element(&runtime), Some(a));
    assert_eq!(observed.get(), 4);
    assert!(
        selection
            .set_current_element(&runtime, Some(logical_a))
            .unwrap()
    );
    assert_eq!(selection.current_element(&runtime), Some(logical_a));
    assert_eq!(selection.current_render(&runtime), Some(a_render));
    assert_eq!(observed.get(), 5);
    assert!(
        !selection
            .set_current_element(&runtime, Some(logical_a))
            .unwrap()
    );
    assert_eq!(observed.get(), 5);
    drop(listener);
    selection.clear();
    assert_eq!(observed.get(), 5);
}

#[test]
fn removing_candidates_does_not_change_the_live_selection_or_notify() {
    let runtime = mounted();
    let a = element(&runtime, "a");
    let a_render = runtime.tree().render_id(a).unwrap();
    let mut selection = FlutterInspectorSelection::new(&runtime);
    let calls = Rc::new(Cell::new(0));
    let _subscription = selection.add_listener({
        let calls = calls.clone();
        move || calls.set(calls.get() + 1)
    });
    selection.set_candidates(&runtime, vec![a_render]).unwrap();
    selection.clear_candidates();
    assert!(selection.candidates().is_empty());
    assert_eq!(selection.index(), 0);
    assert_eq!(selection.current_element(&runtime), Some(a));
    assert_eq!(selection.current_render(&runtime), Some(a_render));
    assert_eq!(calls.get(), 1);

    selection.set_index(&runtime, 100).unwrap();
    assert_eq!(selection.current_element(&runtime), None);
    assert_eq!(selection.current_render(&runtime), None);
    assert_eq!(calls.get(), 2);
}

#[test]
fn a_retired_or_foreign_arena_handle_is_not_treated_as_live() {
    let mut runtime = mounted();
    let other = mounted();
    let a = element(&runtime, "a");
    let a_render = runtime.tree().render_id(a).unwrap();
    let mut selection = FlutterInspectorSelection::new(&runtime);
    selection
        .set_current_render(&runtime, Some(a_render))
        .unwrap();
    assert_eq!(selection.current_render(&other), None);
    assert_eq!(selection.current_element(&other), None);
    assert_eq!(
        selection.set_current_element(&other, Some(element(&other, "a"))),
        Err(InspectorSelectionRuntimeMismatch)
    );
    assert_eq!(selection.current_render(&runtime), Some(a_render));
    runtime
        .schedule_update(runtime.tree().root().unwrap(), scene(false))
        .unwrap();
    frame(&mut runtime);
    assert_eq!(selection.current_element(&runtime), None);
    assert_eq!(selection.current_render(&runtime), None);
    assert!(selection.set_current_element(&runtime, Some(a)).unwrap());
    assert_eq!(selection.current_render(&runtime), None);
}
