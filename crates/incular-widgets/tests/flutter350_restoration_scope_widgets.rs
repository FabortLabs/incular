//! Mounted restoration-scope dependency and ownership checks.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use incular_config::Constraints;
use incular_core::{RestorationBackend, RestorationKey, RestorationScope, Size};
use incular_widgets::{
    LayoutBuilder, RootRestorationScope, SizedBox, UnmanagedRestorationScope, Widget,
    current_restoration_scope,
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
