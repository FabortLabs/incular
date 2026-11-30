use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_navigation::{Navigator, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{SizedBox, Stack, Widget, internal::Key};

const VIEW: Size = Size {
    width: 200.,
    height: 160.,
};

struct Hosted {
    runtime: Runtime,
    root: Navigator,
    inner: Navigator,
    root_key: Key,
    inner_key: Key,
}

impl Hosted {
    fn mount() -> Self {
        let root = Navigator::new();
        let inner = Navigator::new();
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let scope = runtime.spawner().scope();
        let root_outlet = Rc::new(RefCell::new(RouteOutlet::new(&root, &scope)));
        let inner_outlet = Rc::new(RefCell::new(RouteOutlet::new(&inner, &scope)));
        inner.push(Route::new("/inner", SizedBox::expand()));
        let inner_widget = RouteOutlet::nested_widget(&inner_outlet);
        let inner_key = inner_outlet.borrow().widget().key().unwrap().clone();
        root.push(Route::new("/root", inner_widget));
        let root_key = root_outlet.borrow().widget().key().unwrap().clone();
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let root_outlet = root_outlet.clone();
                move || Stack::new([root_outlet.borrow().widget()]).into()
            })
            .unwrap();
        let bounds = Constraints::tight(VIEW);
        runtime.run_frame(bounds).unwrap();
        RouteOutlet::attach(&root_outlet, &mut runtime).unwrap();
        RouteOutlet::attach_nested(&root_outlet, &inner_outlet).unwrap();
        RouteOutlet::present_frame(&root_outlet, &mut runtime, bounds).unwrap();
        Self {
            runtime,
            root,
            inner,
            root_key,
            inner_key,
        }
    }

    fn assert_lookup(
        &self,
        key: &Key,
        select: impl FnOnce(&incular_widgets::BuildContext<'_>) -> Navigator,
        expected: &Navigator,
        untouched: &Navigator,
    ) {
        let tree = self.runtime.tree();
        let id = tree
            .element_with_key(key)
            .expect("a mounted outlet's own element");
        let got = tree.with_element_context(id, select).unwrap();
        let to = got.push(Route::new("/verified identity", SizedBox::shrink()));
        assert_eq!(expected.current().unwrap().id, to);
        assert_eq!(expected.current().unwrap().name, "/verified identity");
        assert_ne!(untouched.current().unwrap().name, "/verified identity");
    }
}

/// navigator_test.dart:3116
#[test]
fn navigator_of_accepts_the_navigators_own_mounted_context() {
    let hosted = Hosted::mount();
    hosted.assert_lookup(&hosted.root_key, Navigator::of, &hosted.root, &hosted.inner);
}

/// navigator_test.dart:3126
#[test]
fn root_navigator_lookup_accepts_the_child_navigators_own_context() {
    let hosted = Hosted::mount();
    hosted.assert_lookup(
        &hosted.inner_key,
        Navigator::root_of,
        &hosted.root,
        &hosted.inner,
    );
}

/// navigator_test.dart:3150 (the upstream body calls `of`, despite its title)
#[test]
fn required_lookup_fails_without_a_navigator_in_the_mounted_context() {
    let runtime = Runtime::new(SizedBox::shrink().into()).unwrap();
    let tree = runtime.tree();
    let root = tree.root().unwrap();
    let error = tree
        .with_element_context(root, |context| {
            catch_unwind(AssertUnwindSafe(|| Navigator::of(context)))
                .err()
                .unwrap()
        })
        .unwrap();
    let message = error
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| error.downcast_ref::<String>().map(String::as_str))
        .unwrap();
    assert!(message.starts_with("Navigator operation requested with a context"));
}

/// navigator_test.dart:3159
#[test]
fn optional_lookup_returns_none_without_a_navigator() {
    let runtime = Runtime::new(SizedBox::shrink().into()).unwrap();
    let tree = runtime.tree();
    assert!(
        tree.with_element_context(tree.root().unwrap(), Navigator::maybe_of)
            .unwrap()
            .is_none()
    );
}

/// navigator_test.dart:3167
#[test]
fn optional_lookup_accepts_the_navigators_own_mounted_context() {
    let hosted = Hosted::mount();
    hosted.assert_lookup(
        &hosted.root_key,
        |context| Navigator::maybe_of(context).unwrap(),
        &hosted.root,
        &hosted.inner,
    );
}

/// navigator_test.dart:3178
#[test]
fn optional_root_lookup_accepts_the_child_navigators_own_context() {
    let hosted = Hosted::mount();
    hosted.assert_lookup(
        &hosted.inner_key,
        |context| Navigator::maybe_root_of(context).expect("a root navigator is present"),
        &hosted.root,
        &hosted.inner,
    );
}

#[test]
fn optional_root_lookup_without_a_navigator_does_not_throw() {
    let runtime = Runtime::new(SizedBox::shrink().into()).unwrap();
    let tree = runtime.tree();
    assert!(
        tree.with_element_context(tree.root().unwrap(), Navigator::maybe_root_of)
            .unwrap()
            .is_none()
    );
}
