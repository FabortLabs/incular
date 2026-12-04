//! Mounted BuildContext lookup follows live generational elements.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_widgets::{
    Builder, Container, Stack, StateSetter, StatefulBuilder, Widget,
    internal::{ElementId, Key, WidgetTree},
};

struct Lifetime {
    tree: WidgetTree,
    root: ElementId,
    captured: ElementId,
}

fn host(child: impl Into<Widget>) -> Widget {
    Stack::new([child.into()])
        .text_direction(TextDirection::Ltr)
        .into()
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(90., 40.)))
        .unwrap();
}

impl Lifetime {
    fn mount(child: Widget) -> Self {
        let mut tree = WidgetTree::new();
        let root = tree.mount(host(child.with_key("tested context"))).unwrap();
        frame(&mut tree);
        let captured = tree.element_with_key(&Key::from("tested context")).unwrap();
        let state = Self {
            tree,
            root,
            captured,
        };
        state.check_available();
        state
    }

    fn check_available(&self) {
        assert!(self.tree.element_exists(self.captured));
        assert_eq!(
            self.tree.with_element_context(self.captured, |context| {
                context
                    .find_ancestor_widget(|ancestor| ancestor.debug_type_name() == "Stack")
                    .is_some()
            }),
            Some(true),
        );
    }

    fn remove(&mut self) {
        self.tree.update(self.root, host(Container::new())).unwrap();
        frame(&mut self.tree);
        assert!(!self.tree.element_exists(self.captured));
        self.check_expired();
    }

    fn check_expired(&self) {
        assert_eq!(
            self.tree.with_element_context(self.captured, |_| {
                panic!("inspector must not be called with a stale BuildContext")
            }),
            None::<()>,
        );
    }

    fn check_replacement(&mut self, replacement: Widget) {
        self.tree
            .update(self.root, host(replacement.with_key("tested context")))
            .unwrap();
        frame(&mut self.tree);
        let fresh = self
            .tree
            .element_with_key(&Key::from("tested context"))
            .unwrap();
        assert_ne!(fresh, self.captured);
        assert_eq!(self.tree.with_element_context(fresh, |_| true), Some(true));
        self.check_expired();
    }
}

#[test]
fn a_captured_stateful_element_stops_exposing_its_build_context_on_removal() {
    let setter: Rc<RefCell<Option<StateSetter>>> = Rc::default();
    let builder = StatefulBuilder::new({
        let setter = setter.clone();
        move |_, current| {
            setter.replace(Some(current));
            Container::new().into()
        }
    });
    let mut lifetime = Lifetime::mount(builder.clone().into());
    let saved = setter.borrow().clone().unwrap();
    assert!(saved.is_mounted());
    lifetime.remove();
    assert!(!saved.is_mounted());
    lifetime.check_replacement(builder.into());
    assert!(!saved.is_mounted());
    assert!(setter.borrow().as_ref().unwrap().is_mounted());
}

#[test]
fn a_captured_stateless_element_stops_exposing_its_build_context_on_removal() {
    let builds = Rc::new(Cell::new(0));
    let make = {
        let builds = builds.clone();
        move || {
            Builder::new({
                let builds = builds.clone();
                move |_| {
                    builds.set(builds.get() + 1);
                    Container::new().into()
                }
            })
        }
    };
    let mut lifetime = Lifetime::mount(make().into());
    assert_eq!(builds.get(), 1);
    lifetime.remove();
    assert_eq!(builds.get(), 1);
    lifetime.check_replacement(make().into());
    assert_eq!(builds.get(), 2);
}

#[test]
fn disposing_a_saved_context_cannot_read_a_retired_or_replacement_element() {
    use incular_widgets::DisposableBuildContextError;

    let widget = || Widget::from(StatefulBuilder::new(|_, _| Container::new().into()));
    let mut lifetime = Lifetime::mount(widget());
    let mut handle = lifetime
        .tree
        .with_element_context(lifetime.captured, |ctx| ctx.disposable_context().unwrap())
        .unwrap();
    assert!(!handle.is_disposed());
    assert_eq!(
        handle.with_context(&lifetime.tree, |ctx| {
            ctx.find_ancestor_widget(|ancestor| ancestor.debug_type_name() == "Stack")
                .is_some()
        }),
        Ok(Some(true))
    );
    let other = Lifetime::mount(widget());
    assert_eq!(
        handle.with_context(&other.tree, |_| panic!(
            "foreign tree must not run the query"
        )),
        Err::<Option<()>, _>(DisposableBuildContextError::WrongTree)
    );

    lifetime.remove();
    assert_eq!(
        handle.with_context(&lifetime.tree, |_| panic!(
            "retired element must not run the query"
        )),
        Err::<Option<()>, _>(DisposableBuildContextError::Unmounted)
    );
    lifetime.check_replacement(widget());
    assert_eq!(
        handle.with_context(&lifetime.tree, |_| panic!(
            "replacement must not revive the query"
        )),
        Err::<Option<()>, _>(DisposableBuildContextError::Unmounted)
    );
    assert!(
        lifetime
            .tree
            .with_element_context(lifetime.captured, |_| ())
            .is_none()
    );

    handle.dispose();
    handle.dispose();
    assert!(handle.is_disposed());
    assert_eq!(
        handle.with_context(&lifetime.tree, |_| panic!(
            "disposed handle must not run the query"
        )),
        Ok(None::<()>)
    );
}

#[cfg(debug_assertions)]
#[test]
fn disposable_context_reports_create_and_one_dispose_for_each_owned_handle() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};

    let lifetime = Lifetime::mount(Container::new().into());
    let events = Rc::new(RefCell::new(Vec::new()));
    let _observe = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.class_name == "DisposableBuildContext" {
                events.borrow_mut().push(event);
            }
        }
    });
    let context = || {
        lifetime
            .tree
            .with_element_context(lifetime.captured, |ctx| ctx.disposable_context().unwrap())
            .unwrap()
    };
    let mut explicit = context();
    assert_eq!(events.borrow().len(), 1);
    explicit.dispose();
    explicit.dispose();
    drop(explicit);
    assert_eq!(events.borrow().len(), 2);
    drop(context());

    let events = events.borrow();
    assert_eq!(events.len(), 4);
    for pair in events.as_chunks::<2>().0 {
        assert_eq!(pair[0].kind, ObjectEventKind::Created);
        assert_eq!(pair[1].kind, ObjectEventKind::Disposed);
        assert_eq!(pair[0].id, pair[1].id);
        assert!(pair.iter().all(|event| event.library == "widgets"));
    }
    assert_ne!(events[0].id, events[2].id);
}
