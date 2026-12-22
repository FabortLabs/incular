use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_text::TextStyle;
use incular_widgets::{
    DefaultTextStyle, Directionality, IconTheme, IconThemeData, MediaQuery, MediaQueryData,
    SizedBox, TextDirection, Widget, internal::WidgetTree,
};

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

/// Builds of a child that reads the ambient `T`, after the scope around it is
/// described again with an equal and then with a different value.
fn builds<T: std::any::Any + Clone>(scope: impl Fn(bool, Widget) -> Widget) -> [u32; 3] {
    let count = Rc::new(Cell::new(0));
    let child = Widget::stateful_builder(Rc::new(Cell::new(0)), {
        let count = count.clone();
        move |context| {
            assert!(context.depend_on::<T>().is_some());
            count.set(count.get() + 1);
            SizedBox::shrink().into()
        }
    });
    let bounds = Constraints::tight(Size::new(80., 40.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scope(false, child.clone())).unwrap();
    tree.layout(bounds).unwrap();
    let mounted = count.get();
    [false, true]
        .iter()
        .fold([mounted, 0, 0], |[a, b, _], &different| {
            tree.update(root, scope(different, child.clone())).unwrap();
            tree.layout(bounds).unwrap();
            if different {
                [a, b, count.get()]
            } else {
                [a, count.get(), 0]
            }
        })
}

#[test]
fn a_framework_scope_notifies_only_for_a_different_value() {
    assert_eq!(
        builds::<TextDirection>(|different, child| {
            let direction = if different {
                TextDirection::Rtl
            } else {
                TextDirection::Ltr
            };
            Directionality::new(direction, child).into()
        }),
        [1, 1, 2]
    );
    assert_eq!(
        builds::<MediaQueryData>(|different, child| {
            let data = MediaQueryData {
                scale_factor: if different { 2. } else { 1. },
                ..Default::default()
            };
            MediaQuery::new(data, child).into()
        }),
        [1, 1, 2]
    );
    assert_eq!(
        builds::<TextStyle>(|different, child| {
            let style = TextStyle::new().size(if different { 20. } else { 15. });
            DefaultTextStyle::new(style, child).into()
        }),
        [1, 1, 2]
    );
    assert_eq!(
        builds::<IconTheme>(|different, child| {
            let data = IconThemeData::new().size(if different { 20. } else { 15. });
            IconTheme::from_data(data, child).into()
        }),
        [1, 1, 2]
    );
}
