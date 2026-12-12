//! Flutter 3.50.0 framework_test.dart:1967, exact inherited subscription identity.

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{Builder, SizedBox, Widget, internal::Key};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Inherited(u32);

fn layout(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(100., 100.)))
        .unwrap();
}

#[test]
fn a_mounted_context_reports_the_exact_subscription_only_after_the_read() {
    let observations = Rc::new(RefCell::new(Vec::new()));
    let reader = Widget::from(Builder::new({
        let observations = observations.clone();
        move |context| {
            let provider = context.inherited_provider::<Inherited>().unwrap();
            let before = context.depends_on_provider(&provider);
            assert_eq!(context.depend_on::<Inherited>(), Some(Inherited(1)));
            let after = context.depends_on_provider(&provider);
            observations.borrow_mut().push((before, after));
            SizedBox::new().into()
        }
    }))
    .with_key(1_u64);
    let mut runtime = Runtime::new(Widget::environment_scope(Inherited(1), reader)).unwrap();
    layout(&mut runtime);
    assert_eq!(*observations.borrow(), [(false, true)]);
    let tree = runtime.tree();
    let mounted = tree.element_with_key(&Key::Value(1)).unwrap();
    assert_eq!(
        tree.with_element_context(mounted, |context| {
            let provider = context.inherited_provider::<Inherited>().unwrap();
            context.depends_on_provider(&provider)
        }),
        Some(true)
    );
}

#[test]
fn observing_an_equal_value_does_not_subscribe_to_another_provider() {
    let observations = Rc::new(RefCell::new(Vec::new()));
    let root = Widget::environment_scope(
        Inherited(1),
        Builder::new({
            let observations = observations.clone();
            move |context| {
                let outer = context.inherited_provider::<Inherited>().unwrap();
                Widget::environment_scope(
                    Inherited(1),
                    Builder::new({
                        let observations = observations.clone();
                        move |context| {
                            let inner = context.inherited_provider::<Inherited>().unwrap();
                            assert_eq!(context.depend_on::<Inherited>(), Some(Inherited(1)));
                            observations.borrow_mut().push((
                                inner.same_provider(&outer),
                                context.depends_on_provider(&inner),
                                context.depends_on_provider(&outer),
                            ));
                            SizedBox::new().into()
                        }
                    })
                    .into(),
                )
            }
        })
        .into(),
    );
    let mut runtime = Runtime::new(root).unwrap();
    layout(&mut runtime);
    assert_eq!(*observations.borrow(), [(false, true, false)]);
}
