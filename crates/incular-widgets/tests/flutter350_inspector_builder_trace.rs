//! Deep profiling must observe real builder work, not invalidation requests.
#![cfg(feature = "devtools")]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_devtools_protocol::{DevWidgetId, TracePhase};
use incular_widgets::{
    BuildContext, Builder, Column, SizedBox, StateSetter, StatefulBuilder, Widget,
    internal::WidgetTree,
};

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(100., 80.)))
        .unwrap();
}

fn profiled_builds(tree: &mut WidgetTree) -> Vec<DevWidgetId> {
    let (events, dropped) = tree.take_deep_trace().unwrap();
    assert_eq!(dropped, 0);
    events
        .into_iter()
        .filter_map(|event| (event.phase == TracePhase::Build).then_some(event.node))
        .collect()
}

fn clock_face(_context: &BuildContext<'_>) -> Widget {
    SizedBox::square(10.).into()
}

#[test]
fn a_builder_from_a_function_item_is_captured_on_its_first_real_build() {
    let mut tree = WidgetTree::new();
    tree.begin_deep_trace(128);
    let root = tree
        .mount(Widget::from(Builder::new(clock_face)).track_inspector_source())
        .unwrap();
    frame(&mut tree);
    let id = tree.devtools_id_for_element(root).unwrap();
    assert_eq!(
        tree.element_bounds(root).unwrap().size,
        Size::new(100., 80.)
    );
    assert_eq!(profiled_builds(&mut tree), [id]);

    tree.begin_deep_trace(128);
    frame(&mut tree);
    assert!(profiled_builds(&mut tree).is_empty());
}

#[test]
fn repeated_state_updates_trace_only_the_builders_that_execute_once() {
    let values = Rc::new([const { Cell::new(10.) }; 3]);
    let counts = Rc::new([const { Cell::new(0) }; 3]);
    let setters: Rc<RefCell<[Option<StateSetter>; 3]>> = Rc::default();
    let keys = ["first clock", "second clock", "quiet clock"];
    let clocks = keys.into_iter().enumerate().map(|(index, key)| {
        let (values, counts, setters) = (values.clone(), counts.clone(), setters.clone());
        Widget::from(StatefulBuilder::new(move |_, set_state| {
            counts[index].set(counts[index].get() + 1);
            setters.borrow_mut()[index] = Some(set_state);
            SizedBox::square(values[index].get()).into()
        }))
        .with_key(key)
        .track_inspector_source()
    });
    let mut tree = WidgetTree::new();
    tree.mount(Column::new(clocks).into()).unwrap();
    frame(&mut tree);
    assert!(tree.take_deep_trace().is_none());

    let ids = keys.map(|key| {
        let id = tree.element_with_key(&key.into()).unwrap();
        tree.devtools_id_for_element(id).unwrap()
    });
    tree.begin_deep_trace(128);
    for index in [1, 0, 1, 0, 1] {
        let setter = setters.borrow()[index].clone().unwrap();
        assert!(setter.set_state(|| values[index].set(values[index].get() + 1.)));
    }
    frame(&mut tree);
    assert_eq!(counts.each_ref().map(Cell::get), [2, 2, 1]);
    let traced = profiled_builds(&mut tree);
    assert_eq!(traced.iter().filter(|id| **id == ids[0]).count(), 1);
    assert_eq!(traced.iter().filter(|id| **id == ids[1]).count(), 1);
    assert!(!traced.contains(&ids[2]));
    assert!(tree.take_deep_trace().is_none());
}
