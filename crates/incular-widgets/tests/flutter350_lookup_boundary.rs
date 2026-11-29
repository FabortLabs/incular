//! Inherited lookups on each side of Flutter 3.50.0 LookupBoundary.
use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::internal::WidgetTree;
use incular_widgets::{Builder, Column, InheritedProvider, LookupBoundary, SizedBox, Widget};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Scope(u32);

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
}

#[test]
fn ordinary_inheritance_passes_the_boundary_but_bounded_dependencies_stop() {
    for (outer, inner) in [(Some(2), None), (None, Some(2)), (Some(2), Some(1))] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let reader = Builder::new({
            let log = log.clone();
            move |context| {
                log.borrow_mut().push((
                    context.depend_on::<Scope>(),
                    LookupBoundary::depend_on::<Scope>(context),
                ));
                SizedBox::shrink().into()
            }
        });
        let content: Widget = reader.into();
        let content = match inner {
            Some(inner) => Widget::environment_scope(Scope(inner), content),
            None => content,
        };
        let boundary: Widget = LookupBoundary::new(content).into();
        let scene = match outer {
            Some(outer) => Widget::environment_scope(Scope(outer), boundary),
            None => boundary,
        };
        let mut tree = WidgetTree::new();
        tree.mount(scene).unwrap();
        frame(&mut tree);
        assert_eq!(
            &*log.borrow(),
            &[(inner.or(outer).map(Scope), inner.map(Scope))]
        );
    }
}

type Providers = (
    Option<InheritedProvider<Scope>>,
    Option<InheritedProvider<Scope>>,
);

#[test]
fn reads_match_the_visible_provider_identity_without_crossing_the_boundary() {
    for (outer, inner) in [(Some(2), None), (None, Some(2)), (Some(2), Some(1))] {
        let recorded = Rc::new(RefCell::new(None::<Providers>));
        let above = Rc::new(RefCell::new(None::<InheritedProvider<Scope>>));
        let reader = Builder::new({
            let recorded = recorded.clone();
            move |context| {
                *recorded.borrow_mut() = Some((
                    context.inherited_provider(),
                    LookupBoundary::provider(context),
                ));
                SizedBox::shrink().into()
            }
        });
        let reference = Builder::new({
            let above = above.clone();
            move |context| {
                *above.borrow_mut() = context.inherited_provider();
                SizedBox::shrink().into()
            }
        });
        let content: Widget = reader.into();
        let content = match inner {
            Some(inner) => Widget::environment_scope(Scope(inner), content),
            None => content,
        };
        let content = Column::new([Widget::from(reference), LookupBoundary::new(content).into()]);
        let scene = match outer {
            Some(outer) => Widget::environment_scope(Scope(outer), content.into()),
            None => content.into(),
        };
        let mut tree = WidgetTree::new();
        tree.mount(scene).unwrap();
        frame(&mut tree);
        let results = recorded.borrow();
        let (plain, bounded) = results.as_ref().unwrap();
        let plain = plain.as_ref().unwrap();
        assert_eq!(*plain.value(), Scope(inner.or(outer).unwrap()));
        if let Some(inner) = inner {
            let bounded = bounded.as_ref().unwrap();
            assert_eq!(*bounded.value(), Scope(inner));
            assert!(plain.same_provider(bounded));
            if let Some(above) = above.borrow().as_ref() {
                assert!(!bounded.same_provider(above));
            }
        } else {
            assert!(bounded.is_none());
            assert!(plain.same_provider(above.borrow().as_ref().unwrap()));
        }
    }
}

#[test]
fn only_a_subscribing_lookup_rebuilds_when_its_provider_changes() {
    for subscribe in [true, false] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let reader: Widget = Builder::new({
            let log = log.clone();
            move |context| {
                let value = if subscribe {
                    LookupBoundary::depend_on::<Scope>(context)
                } else {
                    LookupBoundary::lookup::<Scope>(context)
                };
                assert!(value.is_some());
                log.borrow_mut().push(value.unwrap());
                SizedBox::shrink().into()
            }
        })
        .into();
        let scene = |value| Widget::environment_scope(Scope(value), reader.clone());
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(1)).unwrap();
        frame(&mut tree);
        tree.update(root, scene(2)).unwrap();
        frame(&mut tree);
        let expected: &[_] = if subscribe {
            &[Scope(1), Scope(2)]
        } else {
            &[Scope(1)]
        };
        assert_eq!(&*log.borrow(), expected);
    }
}

#[test]
fn changes_above_the_boundary_do_not_invalidate_a_local_read() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let reader: Widget = Builder::new({
        let log = log.clone();
        move |context| {
            log.borrow_mut()
                .push(LookupBoundary::depend_on::<Scope>(context));
            SizedBox::shrink().into()
        }
    })
    .into();
    let scene =
        |outer| Widget::environment_scope(Scope(outer), LookupBoundary::new(reader.clone()).into());
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(2)).unwrap();
    frame(&mut tree);
    tree.update(root, scene(3)).unwrap();
    frame(&mut tree);
    assert_eq!(&*log.borrow(), &[None]);
}
