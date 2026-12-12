//! Mounted restoration-scope dependency and ownership checks.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use incular_config::Constraints;
use incular_core::{RestorationBackend, RestorationKey, RestorationScope, Size, ValueNotifier};
use incular_widgets::{
    GlobalKey, LayoutBuilder, RootRestorationScope, RootRestorationState, SizedBox, Stack,
    UnmanagedRestorationScope, Widget, current_restoration_scope,
    internal::{Key, WidgetTree},
};
use serde_json::{Value, json};

#[derive(Default)]
struct Store(RefCell<HashMap<Vec<RestorationKey>, Value>>);

impl RestorationBackend for Store {
    fn read_value(&self, path: &[RestorationKey]) -> Option<Value> {
        self.0.borrow().get(path).cloned()
    }

    fn write_value(&self, path: &[RestorationKey], value: Value) {
        self.0.borrow_mut().insert(path.to_vec(), value);
    }

    fn remove_value(&self, path: &[RestorationKey]) {
        self.0.borrow_mut().remove(path);
    }
}

fn key(id: &str) -> RestorationKey {
    RestorationKey::new(id).unwrap()
}

fn root() -> RestorationScope {
    RestorationScope::root(Rc::new(Store::default()))
}

const SPY: Key = Key::Value(350_911);
type Seen = Rc<RefCell<Vec<Option<RestorationScope>>>>;

fn child() -> (Widget, Seen) {
    let seen = Seen::default();
    let observed = seen.clone();
    let child = Widget::from(LayoutBuilder::new(move |context, _| {
        observed
            .borrow_mut()
            .push(current_restoration_scope(context));
        SizedBox::shrink().into()
    }))
    .with_key(SPY.clone());
    (child, seen)
}

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(80., 40.)))
        .unwrap();
}

#[test]
fn unmanaged_scope_notifies_the_same_descendant_when_the_bucket_changes() {
    let first = root().child(key("foo"));
    let second = root().child(key("foo2"));
    let (child, seen) = child();
    let mut tree = WidgetTree::new();
    let owner = tree
        .mount(UnmanagedRestorationScope::with_scope(first.clone(), child.clone()).into())
        .unwrap();
    layout(&mut tree);
    let spy = tree.element_with_key(&SPY).unwrap();
    assert_eq!(*seen.borrow(), [Some(first.clone())]);

    tree.update(
        owner,
        UnmanagedRestorationScope::with_scope(second.clone(), child).into(),
    )
    .unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&SPY), Some(spy));
    assert_eq!(*seen.borrow(), [Some(first), Some(second)]);
}

#[test]
fn null_unmanaged_scope_deliberately_shadows_an_enabled_ancestor() {
    let (child, seen) = child();
    let ambient = root();
    ambient.set_json(&key("foo"), json!(22));
    let mut tree = WidgetTree::new();
    tree.mount(
        UnmanagedRestorationScope::with_scope(
            ambient.clone(),
            UnmanagedRestorationScope::new(child),
        )
        .into(),
    )
    .unwrap();
    layout(&mut tree);
    assert_eq!(*seen.borrow(), [None]);
    assert_eq!(ambient.get_json(&key("foo")), Some(json!(22)));
}

#[test]
fn claimed_root_child_reads_parent_data_and_null_id_disables_the_same_descendant() {
    let (child, seen) = child();
    let ambient = root();
    let seeded = ambient.child(key("child1"));
    seeded.set_json(&key("foo"), json!(22));
    let unrelated = root();
    unrelated
        .child(key("child1"))
        .set_json(&key("foo"), json!(99));
    let make = |enabled: bool| {
        UnmanagedRestorationScope::with_scope(
            ambient.clone(),
            RootRestorationScope::with_optional_scope(
                Some(unrelated.clone()),
                enabled.then_some("child1"),
                child.clone(),
            ),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let owner = tree.mount(make(false)).unwrap();
    layout(&mut tree);
    let spy = tree.element_with_key(&SPY).unwrap();
    assert_eq!(*seen.borrow().last().unwrap(), None);

    tree.update(owner, make(true)).unwrap();
    layout(&mut tree);
    let observed = seen.borrow().last().unwrap().clone().unwrap();
    assert_eq!(observed, seeded);
    assert_eq!(observed.get_json(&key("foo")), Some(json!(22)));

    tree.update(owner, make(false)).unwrap();
    layout(&mut tree);
    assert_eq!(*seen.borrow().last().unwrap(), None);
    assert_eq!(tree.element_with_key(&SPY), Some(spy));
}

#[test]
fn required_lookup_reports_missing_restoration_then_recovers_for_the_same_descendant() {
    use incular_widgets::{RestorationScopeUnavailable, require_restoration_scope};

    let seen = Rc::new(RefCell::new(Vec::new()));
    let observed = seen.clone();
    let child = Widget::from(LayoutBuilder::new(move |context, _| {
        observed
            .borrow_mut()
            .push(require_restoration_scope(context));
        SizedBox::shrink().into()
    }))
    .with_key(SPY.clone());
    let mut tree = WidgetTree::new();
    let owner = tree
        .mount(UnmanagedRestorationScope::new(child.clone()).into())
        .unwrap();
    layout(&mut tree);
    let spy = tree.element_with_key(&SPY).unwrap();
    let error = seen.borrow()[0].clone().unwrap_err();
    assert_eq!(error, RestorationScopeUnavailable);
    assert!(
        error
            .to_string()
            .contains("State restoration must be enabled")
    );

    let scope = root().child(key("test scope")).child(key("test"));
    tree.update(
        owner,
        UnmanagedRestorationScope::with_scope(scope.clone(), child).into(),
    )
    .unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&SPY), Some(spy));
    assert_eq!(
        *seen.borrow(),
        [Err(RestorationScopeUnavailable), Ok(scope)]
    );
}

fn reactive_root(
    source: &ValueNotifier<RootRestorationState>,
    id: Option<&str>,
    child: Widget,
) -> Widget {
    let root = RootRestorationScope::with_optional_scope(None, id, child);
    root.root_state(source.clone()).into()
}

#[test]
fn initially_pending_root_does_not_mount_the_child_but_ready_empty_does() {
    let source = ValueNotifier::new(RootRestorationState::Pending);
    let (child, seen) = child();
    let mut tree = WidgetTree::new();
    tree.mount(reactive_root(&source, Some("root-child"), child))
        .unwrap();
    layout(&mut tree);
    assert!(source.has_listeners());
    assert!(seen.borrow().is_empty());
    assert_eq!(tree.element_with_key(&SPY), None);

    assert!(source.set_value(RootRestorationState::Ready(None)));
    layout(&mut tree);
    let retained = tree.element_with_key(&SPY).unwrap();
    assert_eq!(*seen.borrow(), [None]);

    let replacement = root();
    replacement
        .child(key("root-child"))
        .set_json(&key("foo"), json!(22));
    assert!(source.set_value(RootRestorationState::Ready(Some(replacement.clone()))));
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&SPY), Some(retained));
    let values = seen.borrow();
    let restored = values.last().unwrap().as_ref().unwrap();
    assert_eq!(restored, &replacement.child(key("root-child")));
    assert_eq!(restored.get_json(&key("foo")), Some(json!(22)));
}

#[test]
fn synchronous_root_replacement_and_null_preserve_the_child() {
    let initial = root();
    let source = ValueNotifier::new(RootRestorationState::Ready(Some(initial.clone())));
    let (child, seen) = child();
    let mut tree = WidgetTree::new();
    tree.mount(reactive_root(&source, Some("root-child"), child))
        .unwrap();
    layout(&mut tree);
    let retained = tree.element_with_key(&SPY).unwrap();
    let original = seen.borrow()[0].clone().unwrap();
    assert_eq!(original, initial.child(key("root-child")));
    original.set_json(&key("foo"), json!(42));

    let replacement = root();
    replacement
        .child(key("root-child"))
        .set_json(&key("foo"), json!(22));
    assert!(source.set_value(RootRestorationState::Ready(Some(replacement.clone()))));
    layout(&mut tree);
    let restored = seen.borrow().last().unwrap().clone().unwrap();
    assert_ne!(restored, original);
    assert_eq!(restored, replacement.child(key("root-child")));
    assert_eq!(restored.get_json(&key("foo")), Some(json!(22)));

    assert!(source.set_value(RootRestorationState::Ready(None)));
    layout(&mut tree);
    assert_eq!(*seen.borrow().last().unwrap(), None);
    assert_eq!(tree.element_with_key(&SPY), Some(retained));
}

#[test]
fn a_null_id_skips_the_root_and_enabling_it_does_not_hide_a_mounted_child() {
    let source = ValueNotifier::new(RootRestorationState::Pending);
    let (child, seen) = child();
    let mut tree = WidgetTree::new();
    let owner = tree
        .mount(reactive_root(&source, None, child.clone()))
        .unwrap();
    layout(&mut tree);
    let retained = tree.element_with_key(&SPY).unwrap();
    assert_eq!(*seen.borrow(), [None]);
    assert!(!source.has_listeners());

    tree.update(
        owner,
        reactive_root(&source, Some("root-child"), child.clone()),
    )
    .unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&SPY), Some(retained));
    assert_eq!(*seen.borrow().last().unwrap(), None);
    assert!(source.has_listeners());

    let available = root();
    source.set_value(RootRestorationState::Ready(Some(available.clone())));
    layout(&mut tree);
    assert_eq!(
        *seen.borrow().last().unwrap(),
        Some(available.child(key("root-child")))
    );

    tree.update(owner, reactive_root(&source, None, child))
        .unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&SPY), Some(retained));
    assert_eq!(*seen.borrow().last().unwrap(), None);
    assert!(!source.has_listeners());
}

#[test]
fn globally_keyed_root_follows_ambient_scope_without_listening_to_fallback() {
    let source = ValueNotifier::new(RootRestorationState::Pending);
    let ambient = root();
    let (child, seen) = child();
    let root_key = GlobalKey::new();
    let branch = reactive_root(&source, Some("root-child"), child).with_key(root_key);
    let scoped = || {
        Widget::from(UnmanagedRestorationScope::with_scope(
            ambient.clone(),
            branch.clone(),
        ))
        .with_key("ambient")
    };
    let scene = |child| Widget::from(Stack::new([child]));
    let mut tree = WidgetTree::new();
    let owner = tree.mount(scene(scoped())).unwrap();
    layout(&mut tree);
    let retained = tree.element_with_key(&SPY).unwrap();
    assert_eq!(*seen.borrow(), [Some(ambient.child(key("root-child")))]);
    assert!(!source.has_listeners());

    tree.update(owner, scene(branch.clone())).unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&SPY), Some(retained));
    assert_eq!(*seen.borrow().last().unwrap(), None);
    assert!(source.has_listeners());

    let fallback = root();
    source.set_value(RootRestorationState::Ready(Some(fallback.clone())));
    layout(&mut tree);
    assert_eq!(
        *seen.borrow().last().unwrap(),
        Some(fallback.child(key("root-child")))
    );

    tree.update(owner, scene(scoped())).unwrap();
    layout(&mut tree);
    assert_eq!(
        *seen.borrow().last().unwrap(),
        Some(ambient.child(key("root-child")))
    );
    assert_eq!(tree.element_with_key(&SPY), Some(retained));
    assert!(!source.has_listeners());
}

#[test]
fn the_first_child_build_reads_the_resolved_bucket_without_an_empty_frame() {
    let source = ValueNotifier::new(RootRestorationState::Pending);
    let values = Rc::new(RefCell::new(Vec::new()));
    let seen = values.clone();
    let child = LayoutBuilder::new(move |context, _| {
        let value =
            current_restoration_scope(context).and_then(|scope| scope.get_json(&key("foo")));
        seen.borrow_mut().push(value);
        SizedBox::shrink().into()
    });
    let mut tree = WidgetTree::new();
    tree.mount(reactive_root(&source, Some("root-child"), child.into()))
        .unwrap();
    layout(&mut tree);
    assert!(values.borrow().is_empty());

    let available = root();
    available
        .child(key("root-child"))
        .set_json(&key("foo"), json!(42));
    source.set_value(RootRestorationState::Ready(Some(available)));
    layout(&mut tree);
    assert_eq!(*values.borrow(), [Some(json!(42))]);
}

#[test]
fn native_root_scope_resolves_an_empty_path_without_persisting_a_claim() {
    let store = Rc::new(Store::default());
    let ambient = RestorationScope::root(store.clone());
    let (child, seen) = child();
    let mut tree = WidgetTree::new();
    tree.mount(
        UnmanagedRestorationScope::with_scope(
            ambient,
            RootRestorationScope::new("hello world 1234", child),
        )
        .into(),
    )
    .unwrap();
    layout(&mut tree);
    let values = seen.borrow();
    let observed = values[0].as_ref().unwrap();
    assert_eq!(observed.path(), [key("hello world 1234")]);
    assert!(store.0.borrow().is_empty());
    observed.set_json(&key("foo"), json!(22));
    assert_eq!(
        store
            .0
            .borrow()
            .get(&vec![key("hello world 1234"), key("foo")]),
        Some(&json!(22))
    );
}

#[test]
fn a_native_root_scope_identifier_is_a_namespace_not_a_rename_operation() {
    let ambient = root();
    let original = ambient.child(key("child1"));
    original.set_json(&key("foo"), json!(22));
    let (child, seen) = child();
    let scene = |id| {
        Widget::from(UnmanagedRestorationScope::with_scope(
            ambient.clone(),
            RootRestorationScope::new(id, child.clone()),
        ))
    };
    let mut tree = WidgetTree::new();
    let owner = tree.mount(scene("child1")).unwrap();
    layout(&mut tree);
    let retained = tree.element_with_key(&SPY).unwrap();
    let first = seen.borrow()[0].clone().unwrap();
    assert_eq!(first.get_json(&key("foo")), Some(json!(22)));

    tree.update(owner, scene("something else")).unwrap();
    layout(&mut tree);
    let second = seen.borrow().last().unwrap().clone().unwrap();
    assert_eq!(tree.element_with_key(&SPY), Some(retained));
    assert_eq!(second.path(), [key("something else")]);
    assert_eq!(second.get_json(&key("foo")), None);
    assert_eq!(first.get_json(&key("foo")), Some(json!(22)));
}

#[test]
fn removing_a_nonowning_native_root_scope_does_not_delete_its_persisted_data() {
    let ambient = root();
    let existing = ambient.child(key("child1"));
    existing.set_json(&key("foo"), json!(22));
    let (child, seen) = child();
    let mut tree = WidgetTree::new();
    let owner = tree
        .mount(
            UnmanagedRestorationScope::with_scope(
                ambient.clone(),
                RootRestorationScope::new("child1", child),
            )
            .into(),
        )
        .unwrap();
    layout(&mut tree);
    assert_eq!(*seen.borrow(), [Some(existing.clone())]);
    tree.update(
        owner,
        UnmanagedRestorationScope::with_scope(ambient, SizedBox::shrink()).into(),
    )
    .unwrap();
    layout(&mut tree);
    assert!(tree.element_with_key(&SPY).is_none());
    assert_eq!(existing.get_json(&key("foo")), Some(json!(22)));
}

#[test]
fn moving_a_keyed_native_root_in_and_out_of_a_parent_updates_the_same_child() {
    let ambient = root();
    let (child, seen) = child();
    let scope_key = GlobalKey::new();
    let scope = Widget::from(RootRestorationScope::new("foo", child)).with_key(scope_key);
    let scene = |scoped| {
        let branch = if scoped {
            UnmanagedRestorationScope::with_scope(ambient.clone(), scope.clone()).into()
        } else {
            scope.clone()
        };
        Widget::from(Stack::new([branch]))
    };
    let mut tree = WidgetTree::new();
    let owner = tree.mount(scene(false)).unwrap();
    layout(&mut tree);
    let retained = tree.element_with_key(&SPY).unwrap();
    let retained_scope = tree.element_with_key(&scope_key.into()).unwrap();
    assert_eq!(*seen.borrow(), [None]);

    for (scoped, expected) in [(true, Some(ambient.child(key("foo")))), (false, None)] {
        tree.update(owner, scene(scoped)).unwrap();
        layout(&mut tree);
        assert_eq!(tree.element_with_key(&SPY), Some(retained));
        assert_eq!(
            tree.element_with_key(&scope_key.into()),
            Some(retained_scope)
        );
        assert_eq!(*seen.borrow().last().unwrap(), expected);
    }
}

#[test]
fn keyed_native_root_graft_does_not_implicitly_migrate_its_namespace() {
    let ambient = root();
    let fixed = ambient.child(key("fixed"));
    let first = fixed.child(key("moving-child"));
    let second = ambient.child(key("moving-child"));
    fixed.set_json(&key("sibling"), json!(33));
    let (child, seen) = child();
    let scope_key = GlobalKey::new();
    let scope = Widget::from(RootRestorationScope::new("moving-child", child)).with_key(scope_key);
    let scene = |under_fixed| {
        let branch = if under_fixed {
            RootRestorationScope::new("fixed", scope.clone()).into()
        } else {
            scope.clone()
        };
        Widget::from(UnmanagedRestorationScope::with_scope(
            ambient.clone(),
            Stack::new([branch]),
        ))
    };
    let mut tree = WidgetTree::new();
    let owner = tree.mount(scene(true)).unwrap();
    layout(&mut tree);
    let retained = tree.element_with_key(&SPY).unwrap();
    let first_handle = seen.borrow()[0].clone().unwrap();
    assert_eq!(first_handle, first);
    first_handle.set_json(&key("value"), json!(11));

    tree.update(owner, scene(false)).unwrap();
    layout(&mut tree);
    let next = seen.borrow().last().unwrap().clone().unwrap();
    assert_eq!(tree.element_with_key(&SPY), Some(retained));
    assert_eq!(next, second);
    assert_eq!(next.get_json(&key("value")), None);
    assert_eq!(first_handle.get_json(&key("value")), Some(json!(11)));
    next.set_json(&key("value"), json!(44));
    assert_eq!(first.get_json(&key("value")), Some(json!(11)));
    assert_eq!(second.get_json(&key("value")), Some(json!(44)));
    assert_eq!(fixed.get_json(&key("sibling")), Some(json!(33)));
}

#[test]
fn no_id_and_no_ambient_bucket_leave_the_child_mounted_without_restoration() {
    let (child, seen) = child();
    let mut tree = WidgetTree::new();
    tree.mount(RootRestorationScope::with_optional_scope(None, None::<&str>, child).into())
        .unwrap();
    layout(&mut tree);
    assert!(tree.element_with_key(&SPY).is_some());
    assert_eq!(*seen.borrow(), [None]);
}
