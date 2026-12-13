use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{ChangeNotifier, Size};
use incular_widgets::{Builder, InheritedNotifier, SizedBox, Widget, internal::WidgetTree};

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(80., 40.)))
        .unwrap();
}

#[test]
fn a_listened_scope_rebuilds_on_a_bare_notification_and_unregisters_after_removal() {
    let change = ChangeNotifier::new();
    let observed = Rc::new(RefCell::new(Vec::new()));
    let child = Builder::new({
        let observed = observed.clone();
        move |context| {
            observed
                .borrow_mut()
                .push(InheritedNotifier::<ChangeNotifier>::of(context).is_some());
            SizedBox::shrink().into()
        }
    });
    let named: Widget = InheritedNotifier::listening(Some(change.clone()), child.clone()).into();
    let mut tree = WidgetTree::new();
    let root = tree.mount(named.clone()).unwrap();
    frame(&mut tree);
    assert_eq!(*observed.borrow(), [true]);
    tree.update(root, named.clone()).unwrap();
    frame(&mut tree);
    frame(&mut tree);
    assert_eq!(*observed.borrow(), [true]);

    change.notify_listeners();
    frame(&mut tree);
    assert_eq!(*observed.borrow(), [true, true]);
    tree.update(root, named).unwrap();
    frame(&mut tree);
    assert_eq!(*observed.borrow(), [true, true]);

    tree.update(
        root,
        InheritedNotifier::<ChangeNotifier>::listening(None, child).into(),
    )
    .unwrap();
    frame(&mut tree);
    assert_eq!(*observed.borrow(), [true, true, false]);
    change.notify_listeners();
    frame(&mut tree);
    assert_eq!(*observed.borrow(), [true, true, false]);
}

#[test]
fn an_untracked_listenable_get_does_not_subscribe_and_an_inner_none_shadows_the_outer_notifier() {
    let outer = ChangeNotifier::new();
    let scope = InheritedNotifier::listening(
        Some(outer.clone()),
        InheritedNotifier::<ChangeNotifier>::listening(
            None,
            Builder::new(|context| {
                assert!(InheritedNotifier::<ChangeNotifier>::get(context).is_none());
                assert!(InheritedNotifier::<ChangeNotifier>::of(context).is_none());
                SizedBox::shrink().into()
            }),
        ),
    );
    let mut tree = WidgetTree::new();
    tree.mount(scope.into()).unwrap();
    frame(&mut tree);
    outer.notify_listeners();
    frame(&mut tree);

    let log = Rc::new(RefCell::new(Vec::new()));
    let child = Builder::new({
        let log = log.clone();
        move |context| {
            log.borrow_mut()
                .push(InheritedNotifier::<ChangeNotifier>::get(context).is_some());
            SizedBox::shrink().into()
        }
    });
    let mut tree = WidgetTree::new();
    tree.mount(InheritedNotifier::listening(Some(outer.clone()), child).into())
        .unwrap();
    frame(&mut tree);
    assert_eq!(*log.borrow(), [true]);
    outer.notify_listeners();
    frame(&mut tree);
    assert_eq!(*log.borrow(), [true]);
}
