//! Observable dirty scheduling at Flutter's manual BuildScope boundaries.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_runtime::Runtime;
use incular_widgets::{
    Align, Column, GlobalKey, LayoutBuilder, SizedBox, StateSetter, StatefulBuilder, Widget,
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(150., 90.)))
        .unwrap();
}

#[test]
fn ordinary_frames_drain_only_the_requested_root_scope_or_leaf() {
    let log = Rc::new(RefCell::new(Vec::<&'static str>::new()));
    let root_setter = Rc::<RefCell<Option<StateSetter>>>::default();
    let leaf_setter = Rc::<RefCell<Option<StateSetter>>>::default();
    let width = Rc::new(Cell::new(10.));
    let leaf = Widget::from(StatefulBuilder::new({
        let setter_slot = leaf_setter.clone();
        let log = log.clone();
        let width = width.clone();
        move |_, setter| {
            log.borrow_mut().push("leaf");
            setter_slot.replace(Some(setter));
            Widget::box_(Size::new(width.get(), 10.), Color::WHITE).with_key("tracked output")
        }
    }))
    .with_key("leaf");
    let revision = Rc::new(Cell::new(0));
    let scope = Widget::stateful_builder(revision.clone(), {
        let log = log.clone();
        move |_| {
            log.borrow_mut().push("scope");
            leaf.clone()
        }
    })
    .with_key("scope");
    let outer = StatefulBuilder::new({
        let setter_slot = root_setter.clone();
        let log = log.clone();
        move |_, setter| {
            log.borrow_mut().push("root");
            setter_slot.replace(Some(setter));
            scope.clone()
        }
    });
    let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, outer).into()).unwrap();
    frame(&mut runtime);
    assert_eq!(&*log.borrow(), &["root", "scope", "leaf"]);
    let keys = ["scope", "leaf", "tracked output"];
    let ids = keys.map(|key| runtime.tree().element_with_key(&key.into()).unwrap());
    let check = |runtime: &Runtime, expected: &[&str], width| {
        assert_eq!(&*log.borrow(), expected);
        log.borrow_mut().clear();
        assert_eq!(
            keys.map(|key| runtime.tree().element_with_key(&key.into()).unwrap()),
            ids
        );
        assert_eq!(
            runtime.tree().element_layout_size(ids[2]).unwrap().width,
            width
        );
    };
    log.borrow_mut().clear();

    assert!(root_setter.borrow().as_ref().unwrap().set_state(|| {}));
    frame(&mut runtime);
    check(&runtime, &["root"], 10.);

    revision.set(1);
    frame(&mut runtime);
    check(&runtime, &["scope"], 10.);

    assert!(
        leaf_setter
            .borrow()
            .as_ref()
            .unwrap()
            .set_state(|| width.set(18.))
    );
    frame(&mut runtime);
    check(&runtime, &["leaf"], 18.);

    frame(&mut runtime);
    check(&runtime, &[], 18.);
    runtime.tree().verify_invariants().unwrap();
}

#[test]
fn a_dirty_global_child_is_drained_once_after_moving_under_the_layout_owner() {
    let log = Rc::new(RefCell::new(Vec::<&'static str>::new()));
    let setter_slot = Rc::<RefCell<Option<StateSetter>>>::default();
    let width = Rc::new(Cell::new(10.));
    let key = GlobalKey::new();
    let leaf = Widget::from(StatefulBuilder::new({
        let setter_slot = setter_slot.clone();
        let log = log.clone();
        let width = width.clone();
        move |_, setter| {
            setter_slot.replace(Some(setter));
            log.borrow_mut().push("leaf");
            Widget::box_(Size::new(width.get(), 10.), Color::WHITE).with_key("moved result")
        }
    }))
    .with_key(key);
    let scene = |inside| {
        let scope = Widget::from(LayoutBuilder::new({
            let log = log.clone();
            let leaf = leaf.clone();
            move |_, _| {
                log.borrow_mut().push("scope");
                if inside {
                    leaf.clone()
                } else {
                    SizedBox::shrink().into()
                }
            }
        }))
        .with_key("scope");
        let sibling = if inside {
            SizedBox::shrink().into()
        } else {
            leaf.clone()
        };
        Widget::from(Column::new([scope, sibling]).text_direction(TextDirection::Ltr))
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let leaf = runtime.tree().element_with_key(&key.into()).unwrap();
    let render = runtime.tree().render_id(leaf);
    let scope = runtime.tree().element_with_key(&"scope".into()).unwrap();
    let setter = setter_slot.borrow().as_ref().unwrap().clone();
    log.borrow_mut().clear();

    assert!(setter.set_state(|| width.set(24.)));
    runtime.schedule_update(root, scene(true)).unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.tree().element_with_key(&key.into()), Some(leaf));
    assert_eq!(runtime.tree().render_id(leaf), render);
    assert_eq!(runtime.tree().parent(leaf), Some(scope));
    assert!(setter.is_mounted());
    let output = runtime
        .tree()
        .element_with_key(&"moved result".into())
        .unwrap();
    assert_eq!(
        runtime.tree().element_layout_size(output).unwrap().width,
        24.
    );
    assert_eq!(&*log.borrow(), &["scope", "leaf"]);
    log.borrow_mut().clear();

    frame(&mut runtime);
    assert!(log.borrow().is_empty());
    runtime.tree().verify_invariants().unwrap();
}
