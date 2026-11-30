use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    Column, NavigationBackButtonDispatcher as Dispatcher, NavigatorPopHandler, PopAttempt,
    PopScope, SizedBox, Widget, internal::WidgetTree,
};

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(200., 160.)))
        .unwrap();
}

fn assert_veto(dispatcher: &Dispatcher, expected: bool) {
    let result = dispatcher.dispatch_back();
    assert_eq!((result.handled, result.blocked), (expected, expected));
    assert!(result.pop.as_ref().is_none_or(|attempt| !attempt.did_pop));
    if expected {
        assert!(result.pop.is_some_and(|attempt| attempt.blocked));
    }
}

/// pop_scope_test.dart:366, portable disposition only.
#[test]
fn two_identical_pop_scopes_keep_independent_mount_registrations() {
    let dispatcher = Dispatcher::new();
    // Keep the same descriptor alive independently of both mounted
    // instances. It must not own either instance's registration.
    let scope = Widget::from(
        PopScope::new(SizedBox::square(10.))
            .can_pop(false)
            .dispatcher(dispatcher.clone()),
    );
    let scene = |first, second| {
        Widget::from(Column::new(
            [(first, "scope one"), (second, "scope two")]
                .into_iter()
                .filter(|(mounted, _)| *mounted)
                .map(|(_, name)| scope.clone().with_key(name)),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(true, true)).unwrap();
    layout(&mut tree);
    assert_veto(&dispatcher, true);
    assert_eq!(dispatcher.pop_scope_count(), 2);

    tree.update(root, scene(false, true)).unwrap();
    layout(&mut tree);
    assert_veto(&dispatcher, true);
    assert_eq!(dispatcher.pop_scope_count(), 1);

    tree.update(root, scene(false, false)).unwrap();
    layout(&mut tree);
    assert_veto(&dispatcher, false);
    assert_eq!(dispatcher.pop_scope_count(), 0);
    assert!(
        scope.key().is_none(),
        "the cloneable descriptor is still live"
    );
}

/// pop_scope_test.dart:416, portable nested back routing only.
#[test]
fn an_outer_root_veto_still_handles_back_when_a_nested_root_cannot_pop() {
    let outer = Dispatcher::new();
    let inner = Dispatcher::new();
    inner.set_fallback(PopAttempt::unhandled);
    let nested = NavigatorPopHandler::new(SizedBox::expand())
        .dispatcher(outer.clone())
        .nested_dispatcher(inner);
    let scene = PopScope::new(nested)
        .can_pop(false)
        .dispatcher(outer.clone());
    let controller = scene.controller();
    let mut tree = WidgetTree::new();
    let _root = tree.mount(scene.into()).unwrap();
    layout(&mut tree);

    assert_veto(&outer, true);
    controller.set_can_pop(true);
    assert_veto(&outer, false);
}

#[test]
fn a_retained_scope_rebinds_when_its_inherited_dispatcher_changes() {
    let first = Dispatcher::new();
    let second = Dispatcher::new();
    let scope =
        Widget::from(PopScope::new(SizedBox::expand()).can_pop(false)).with_key("retained scope");
    let scene =
        |dispatcher: &Dispatcher| Widget::environment_scope(dispatcher.clone(), scope.clone());
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(&first)).unwrap();
    layout(&mut tree);
    let key = "retained scope".into();
    let mounted = tree.element_with_key(&key).unwrap();
    assert_eq!([first.pop_scope_count(), second.pop_scope_count()], [1, 0]);

    tree.update(root, scene(&second)).unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&key), Some(mounted));
    assert_eq!([first.pop_scope_count(), second.pop_scope_count()], [0, 1]);
    assert_veto(&first, false);
    assert_veto(&second, true);
}

#[test]
fn identical_listeners_detach_with_their_elements_not_their_descriptor() {
    use incular_widgets::{BackButtonListener, Stack};
    use std::{cell::Cell, rc::Rc};

    let dispatcher = Dispatcher::new();
    let calls = Rc::new(Cell::new(0));
    let listener = Widget::from(
        BackButtonListener::new(SizedBox::square(10.))
            .dispatcher(dispatcher.clone())
            .on_back_button_pressed({
                let calls = calls.clone();
                move || {
                    calls.set(calls.get() + 1);
                    false
                }
            }),
    );
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Stack::new([
                listener.clone().with_key("first"),
                listener.clone().with_key("second"),
            ])
            .into(),
        )
        .unwrap();
    layout(&mut tree);
    assert_eq!(dispatcher.handler_count(), 2);
    assert!(!dispatcher.dispatch_back().handled);
    assert_eq!(calls.get(), 2);

    tree.update(root, Stack::new(Vec::<Widget>::new()).into())
        .unwrap();
    layout(&mut tree);
    assert_eq!(dispatcher.handler_count(), 0);
    assert!(!dispatcher.dispatch_back().handled);
    assert_eq!(calls.get(), 2);
    assert!(listener.key().is_none());
}
