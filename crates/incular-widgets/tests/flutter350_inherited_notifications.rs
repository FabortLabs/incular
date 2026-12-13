use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{SizedBox, Widget, internal::WidgetTree};

#[derive(Clone, Copy)]
struct Value {
    id: u32,
    notify: bool,
}

#[test]
fn a_silent_inherited_replacement_changes_lookup_without_running_dependents() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let compared = Rc::new(RefCell::new(Vec::new()));
    let revision = Rc::new(Cell::new(0));
    let child = Widget::stateful_builder(revision.clone(), {
        let log = log.clone();
        move |context| {
            log.borrow_mut()
                .push(context.depend_on::<Value>().unwrap().id);
            SizedBox::shrink().into()
        }
    });
    let wrap = |id, notify| {
        let compared = compared.clone();
        Widget::environment_scope_with_notification(
            Value { id, notify },
            child.clone(),
            move |old, new| {
                compared.borrow_mut().push((old.id, new.id));
                new.notify
            },
        )
    };
    let bounds = Constraints::tight(Size::new(80., 40.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(wrap(1, true)).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(*log.borrow(), [1]);

    tree.update(root, wrap(2, false)).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(*log.borrow(), [1]);

    tree.update(root, wrap(3, true)).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(*log.borrow(), [1, 3]);
    assert_eq!(*compared.borrow(), [(1, 2), (2, 3)]);

    tree.update(root, wrap(4, false)).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(*log.borrow(), [1, 3]);
    revision.set(1);
    tree.layout(bounds).unwrap();
    assert_eq!(*log.borrow(), [1, 3, 4]);
}
