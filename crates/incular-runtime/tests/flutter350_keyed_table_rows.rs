use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Directionality, Expanded, GlobalKey, SizedBox, StateSetter, StatefulBuilder, Table,
    TableRow, Text, TextDirection, ValueKey, Widget, internal::Key,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
}

fn root(rows: impl IntoIterator<Item = TableRow>) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        Widget::from(Table::from_rows(rows).unwrap()).with_key("table"),
    )
    .into()
}

fn table(runtime: &Runtime) -> incular_widgets::internal::ElementId {
    runtime
        .tree()
        .element_with_key(&Key::from("table"))
        .unwrap()
}

#[test]
fn a_keyed_row_moves_without_replacing_its_unkeyed_stateful_child() {
    let count = Rc::new(Cell::new(0));
    let received = Rc::new(RefCell::new(None::<StateSetter>));
    let scene = |reversed| {
        let child = StatefulBuilder::new({
            let (count, received) = (count.clone(), received.clone());
            move |_, setter| {
                received.borrow_mut().get_or_insert(setter);
                Text::new(format!("A{}", count.get())).into()
            }
        });
        let a = TableRow::new([child]).with_key(ValueKey::new(1_u64));
        let b = TableRow::new([Text::new("b")]);
        root(if reversed { [b, a] } else { [a, b] })
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    let table = table(&runtime);
    let old = runtime.tree().children(table).unwrap().to_vec();
    let bounds = runtime.tree().element_bounds(old[0]).unwrap();
    let setter = received.borrow().clone().unwrap();
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(true)).unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.tree().children(table).unwrap(), [old[1], old[0]]);
    assert!(runtime.tree().element_bounds(old[0]).unwrap().origin.y > bounds.origin.y);
    assert!(setter.set_state(|| count.set(1)));
    frame(&mut runtime);
    assert_eq!(runtime.tree().children(table).unwrap(), [old[1], old[0]]);
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some("A1"))
    );
}

#[test]
fn removing_the_first_keyed_row_disposes_only_its_two_cells() {
    let handles = Rc::new(RefCell::new(std::collections::HashMap::new()));
    let row = |index: u64| {
        let children = (1..=2).map(|offset| {
            let key = index * 10 + offset;
            Widget::from(StatefulBuilder::new({
                let handles = handles.clone();
                move |_, setter| {
                    handles.borrow_mut().entry(key).or_insert(setter);
                    Text::new(key.to_string()).into()
                }
            }))
            .with_key(Key::Value(key))
        });
        TableRow::new(children).with_key(ValueKey::new(index))
    };
    let mut runtime = Runtime::new(root([row(1), row(2)])).unwrap();
    frame(&mut runtime);
    let table = table(&runtime);
    let old = runtime.tree().children(table).unwrap().to_vec();
    for key in [11, 12, 21, 22] {
        let handle: StateSetter = handles.borrow()[&key].clone();
        assert!(handle.set_state(|| {}));
    }
    let root_id = runtime.tree().root().unwrap();
    runtime.schedule_update(root_id, root([row(2)])).unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.tree().children(table).unwrap(), &old[2..]);
    assert!(
        old[..2]
            .iter()
            .all(|&id| !runtime.tree().element_exists(id))
    );
    for key in [11, 12] {
        assert!(!handles.borrow()[&key].set_state(|| panic!("removed cell ran its setter")));
    }
    for key in [21, 22] {
        assert!(handles.borrow()[&key].set_state(|| {}));
    }
}

#[test]
fn equal_local_cell_keys_are_scoped_to_their_distinct_explicit_rows() {
    let row = |key| {
        TableRow::new([Widget::from(SizedBox::square(20.)).with_key("cell")])
            .with_key(ValueKey::new(key))
    };
    let mut runtime = Runtime::new(root([row(1_u64), row(2)])).unwrap();
    frame(&mut runtime);
    let table = table(&runtime);
    let old = runtime.tree().children(table).unwrap().to_vec();
    assert_ne!(old[0], old[1]);
    let root_id = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root_id, root([row(2), row(1)]))
        .unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.tree().children(table).unwrap(), [old[1], old[0]]);
}

#[test]
fn moving_a_global_key_to_an_earlier_row_does_not_retire_its_old_slot_twice() {
    let key = GlobalKey::new();
    let scene = |moved| {
        let global = Widget::from(SizedBox::square(20.)).with_key(key);
        let local = Widget::from(SizedBox::square(10.)).with_key("local");
        let [first, second] = if moved {
            [global, local]
        } else {
            [local, global]
        };
        root([
            TableRow::new([first]).with_key(ValueKey::new(1_u64)),
            TableRow::new([second]).with_key(ValueKey::new(2_u64)),
        ])
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    let table = table(&runtime);
    let old = runtime.tree().children(table).unwrap().to_vec();
    let render = runtime.tree().render_id(old[1]).unwrap();
    let root_id = runtime.tree().root().unwrap();
    runtime.schedule_update(root_id, scene(true)).unwrap();
    frame(&mut runtime);
    let current = runtime.tree().children(table).unwrap();
    assert_eq!(current[0], old[1]);
    assert_eq!(runtime.tree().render_id(current[0]), Some(render));
    assert_ne!(current[1], old[0]);
    assert!(!runtime.tree().element_exists(old[0]));
}

#[test]
fn a_global_cell_can_reparent_outside_its_table_before_it_lays_out_again() {
    let key = GlobalKey::new();
    let scene = |moved| {
        let stateful = || {
            Widget::from(StatefulBuilder::new(|_, _| Text::new("retained").into())).with_key(key)
        };
        let ordinary =
            || [1_u64, 2].map(|id| Widget::from(SizedBox::square(20.)).with_key(Key::Value(id)));
        let [first, last] = ordinary();
        let cells = if moved {
            vec![first, last]
        } else {
            vec![first, stateful(), last]
        };
        let table = Table::from_rows([TableRow::new(cells)]).unwrap();
        let keyed = Widget::from(Expanded::new(table)).with_key("table-wrapper");
        let children = if moved {
            vec![Expanded::new(stateful()).into(), keyed]
        } else {
            vec![keyed]
        };
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Column::new(children),
        ))
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    let wrapper = runtime
        .tree()
        .element_with_key(&Key::from("table-wrapper"))
        .unwrap();
    let table = runtime.tree().children(wrapper).unwrap()[0];
    let table_render = runtime.tree().render_id(table).unwrap();
    let global = runtime.tree().element_with_key(&key.into()).unwrap();
    let global_render = runtime.tree().render_id(global).unwrap();
    assert_eq!(runtime.tree().children(table).unwrap().len(), 3);
    let root_id = runtime.tree().root().unwrap();
    runtime.schedule_update(root_id, scene(true)).unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.tree().render_id(table), Some(table_render));
    assert_eq!(runtime.tree().children(table).unwrap().len(), 2);
    assert_eq!(runtime.tree().element_with_key(&key.into()), Some(global));
    assert_eq!(runtime.tree().render_id(global), Some(global_render));
    assert_ne!(runtime.tree().parent(global), Some(table));
}

#[test]
fn duplicate_row_keys_and_duplicate_cells_inside_one_row_are_rejected() {
    let a = || TableRow::new([SizedBox::shrink()]).with_key(ValueKey::new(1_u64));
    let error = Runtime::new(root([a(), a()]))
        .err()
        .expect("duplicate row keys");
    assert!(error.to_string().contains("duplicate TableRow key"));
    let cell = || Widget::from(SizedBox::shrink()).with_key("cell");
    let error = Runtime::new(root([TableRow::new([cell(), cell()])]))
        .err()
        .expect("duplicate local cells within a row");
    // Flutter's MultiChildRenderObjectElement duplicate-key report.
    assert!(
        error.to_string().contains("Duplicate keys found."),
        "{error}"
    );
}
