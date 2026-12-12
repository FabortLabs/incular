//! The debug flag observes actual build work, not an entire layout pass.
#![cfg(debug_assertions)]

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    Builder, DependencyEffect, SizedBox, StatefulBuilder, Widget,
    internal::{Key, WidgetTree},
};

fn layout(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(80., 40.)))
        .unwrap();
}

#[test]
fn a_stateless_builder_is_doing_build_but_external_inspection_is_not() {
    let observed = Rc::new(Cell::new(None));
    let widget = Builder::new({
        let observed = observed.clone();
        move |context| {
            observed.set(Some(context.debug_doing_build()));
            SizedBox::square(10.).into()
        }
    });
    let mut tree = WidgetTree::new();
    let element = tree.mount(widget.into()).unwrap();
    layout(&mut tree);
    assert_eq!(observed.get(), Some(true));
    assert_eq!(
        tree.with_element_context(element, |context| context.debug_doing_build()),
        Some(false)
    );
}

#[test]
fn dependency_effects_stay_outside_build_during_initial_and_inherited_updates() {
    let trace = Rc::new(RefCell::new(Vec::new()));
    let key = Key::from("stateful");
    let stateful = Widget::from(StatefulBuilder::new({
        let trace = trace.clone();
        move |context, _| {
            let value = context.depend_on::<u32>().unwrap();
            trace
                .borrow_mut()
                .push(("build", value, context.debug_doing_build()));
            SizedBox::square(value as f32).into()
        }
    }))
    .with_key(key.clone());
    let child = Widget::from(DependencyEffect::new(stateful, {
        let trace = trace.clone();
        move |context| {
            let value = context.depend_on::<u32>().unwrap();
            trace
                .borrow_mut()
                .push(("effect", value, context.debug_doing_build()));
        }
    }));
    let mut tree = WidgetTree::new();
    let parent = tree
        .mount(Widget::environment_scope(10_u32, child.clone()))
        .unwrap();
    layout(&mut tree);
    let element = tree.element_with_key(&key).unwrap();
    assert_eq!(
        tree.with_element_context(element, |context| context.debug_doing_build()),
        Some(false)
    );

    tree.update(parent, Widget::environment_scope(20_u32, child))
        .unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&key), Some(element));
    assert_eq!(
        tree.with_element_context(element, |context| context.debug_doing_build()),
        Some(false)
    );
    assert_eq!(
        *trace.borrow(),
        [
            ("effect", 10, false),
            ("build", 10, true),
            ("effect", 20, false),
            ("build", 20, true),
        ]
    );
}

#[test]
fn a_stateful_build_decorator_never_wraps_the_dependency_callback() {
    struct Restore<'a>(&'a Cell<bool>);
    impl Drop for Restore<'_> {
        fn drop(&mut self) {
            self.0.set(false);
        }
    }

    let active = Rc::new(Cell::new(false));
    let trace = Rc::new(RefCell::new(Vec::new()));
    let key = Key::from("decorated builder");
    let builder = Widget::from(StatefulBuilder::new({
        let (active, trace) = (active.clone(), trace.clone());
        move |context, _| {
            assert!(!active.replace(true));
            let _restore = Restore(&active);
            let value = context.depend_on::<u32>().unwrap();
            trace.borrow_mut().push(("build", value, active.get()));
            SizedBox::square(value as f32).into()
        }
    }))
    .with_key(key.clone());
    let child = Widget::from(DependencyEffect::new(builder, {
        let (active, trace) = (active.clone(), trace.clone());
        move |context| {
            let value = context.depend_on::<u32>().unwrap();
            trace
                .borrow_mut()
                .push(("dependencies", value, active.get()));
        }
    }));
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Widget::environment_scope(10_u32, child.clone()))
        .unwrap();
    layout(&mut tree);
    let stateful = tree.element_with_key(&key).unwrap();
    tree.update(root, Widget::environment_scope(20_u32, child))
        .unwrap();
    layout(&mut tree);
    assert_eq!(tree.element_with_key(&key), Some(stateful));
    assert!(!active.get());
    assert_eq!(
        *trace.borrow(),
        [
            ("dependencies", 10, false),
            ("build", 10, true),
            ("dependencies", 20, false),
            ("build", 20, true),
        ]
    );
}
