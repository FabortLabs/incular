//! Inherited lookups on each side of Flutter 3.50.0 LookupBoundary.
use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::internal::WidgetTree;
use incular_widgets::{
    Builder, Column, GlobalKey, InheritedProvider, LookupBoundary, SizedBox, Widget,
};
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

fn keyed_box(key: u64, child: impl Into<Widget>) -> Widget {
    Widget::from(SizedBox::new().height(10.).child(child))
        .with_key(incular_widgets::internal::Key::Value(key))
}

fn keyed_boundary(key: u64, child: impl Into<Widget>) -> Widget {
    Widget::from(LookupBoundary::new(child)).with_key(incular_widgets::internal::Key::Value(key))
}

#[test]
fn ancestor_walk_includes_the_boundary_and_can_stop_before_it() {
    use incular_widgets::internal::Key;
    let walks = Rc::new(RefCell::new(None));
    let target = Builder::new({
        let walks = walks.clone();
        move |context| {
            let mut plain = Vec::new();
            let mut bounded = Vec::new();
            let mut early = Vec::new();
            context.visit_ancestor_elements(|id, _| {
                plain.push(id);
                true
            });
            LookupBoundary::visit_ancestor_elements(context, |id, _| {
                bounded.push(id);
                true
            });
            LookupBoundary::visit_ancestor_elements(context, |id, widget| {
                early.push(id);
                widget.key() != Some(&Key::Value(3))
            });
            *walks.borrow_mut() = Some((plain, bounded, early));
            SizedBox::shrink().into()
        }
    });
    let scene = keyed_box(
        0,
        keyed_box(1, keyed_boundary(2, keyed_box(3, keyed_box(4, target)))),
    );
    let mut tree = WidgetTree::new();
    tree.mount(scene).unwrap();
    frame(&mut tree);
    let ids = [4, 3, 2, 1, 0].map(|key| tree.element_with_key(&Key::Value(key)).unwrap());
    let (plain, bounded, early) = walks.borrow_mut().take().unwrap();
    assert_eq!(plain, ids);
    assert_eq!(bounded, ids[..3]);
    assert_eq!(early, ids[..2]);
}

#[test]
fn only_direct_boundary_children_are_omitted_by_bounded_child_visits() {
    use incular_widgets::internal::Key;
    let leaf = SizedBox::shrink();
    let scene = Column::new([
        keyed_boundary(1, leaf.clone()),
        keyed_box(2, keyed_boundary(4, leaf.clone())),
        keyed_box(3, leaf),
    ]);
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene.into()).unwrap();
    frame(&mut tree);
    let ids = [1, 2, 3].map(|key| tree.element_with_key(&Key::Value(key)).unwrap());
    tree.with_element_context(root, |context| {
        let (mut plain, mut bounded) = (Vec::new(), Vec::new());
        context.visit_child_elements(|id, _| plain.push(id));
        LookupBoundary::visit_child_elements(context, |id, _| bounded.push(id));
        assert_eq!(plain, ids);
        assert_eq!(bounded, ids[1..]);
    })
    .unwrap();
}

#[test]
fn widget_search_finds_the_nearest_matching_node_or_boundary() {
    use incular_widgets::internal::Key;
    for (outer, boundary, inner) in [
        (true, true, false),
        (true, true, true),
        (false, false, false),
    ] {
        let (outer_key, boundary_key, inner_key) = (11, 12, 13);
        let target_id = Key::Value(14);
        let leaf = Widget::from(SizedBox::shrink()).with_key(target_id.clone());
        let inner = if inner {
            keyed_box(inner_key, leaf)
        } else {
            leaf
        };
        let bounded = if boundary {
            keyed_boundary(boundary_key, inner)
        } else {
            inner
        };
        let scene = if outer {
            keyed_box(outer_key, bounded)
        } else {
            bounded
        };
        let mut tree = WidgetTree::new();
        tree.mount(scene).unwrap();
        frame(&mut tree);
        let leaf = tree.element_with_key(&target_id).unwrap();
        let id = |key| tree.element_with_key(&Key::Value(key));
        tree.with_element_context(leaf, |context| {
            let sized = |widget: &Widget| widget.debug_type_name() == "ConstrainedBox";
            let plain = context.find_ancestor_widget(sized).map(|(id, _)| id);
            let bounded = LookupBoundary::find_ancestor_widget(context, sized).map(|(id, _)| id);
            assert_eq!(plain, id(inner_key).or(id(outer_key)));
            assert_eq!(bounded, id(inner_key));
            let plain_boundary = context.find_ancestor_widget(Widget::is_lookup_boundary);
            let visible_boundary =
                LookupBoundary::find_ancestor_widget(context, Widget::is_lookup_boundary);
            assert_eq!(plain_boundary.map(|(id, _)| id), id(boundary_key));
            assert_eq!(visible_boundary.map(|(id, _)| id), id(boundary_key));
        })
        .unwrap();
    }
}

#[cfg(debug_assertions)]
#[test]
fn diagnostic_distinguishes_hidden_ancestors_from_visible_or_missing_ones() {
    use incular_widgets::internal::Key;
    for (has_boundary, outer, inner, expected) in [
        (true, true, false, true),
        (true, true, true, false),
        (false, true, false, false),
        (false, false, false, false),
    ] {
        let target = Widget::from(SizedBox::shrink()).with_key(Key::Value(21));
        let inner = if inner { keyed_box(22, target) } else { target };
        let fenced = if has_boundary {
            keyed_boundary(23, inner)
        } else {
            inner
        };
        let scene = if outer { keyed_box(24, fenced) } else { fenced };
        let mut tree = WidgetTree::new();
        tree.mount(scene).unwrap();
        frame(&mut tree);
        let target = tree.element_with_key(&Key::Value(21)).unwrap();
        let hidden = tree
            .with_element_context(target, |context| {
                LookupBoundary::debug_is_hiding_ancestor_widget(context, |widget| {
                    widget.debug_type_name() == "ConstrainedBox"
                })
            })
            .unwrap();
        assert_eq!(hidden, expected);
    }
}

#[derive(Debug)]
struct AppState(u32);

fn mounted_box(
    tag: u32,
    seen: &Rc<RefCell<Vec<(u32, *const AppState)>>>,
    child: impl Into<Widget>,
) -> Widget {
    let child = child.into();
    let seen = seen.clone();
    Widget::with_mounted_value(
        move || AppState(tag),
        move |state, _| {
            seen.borrow_mut().push((state.0, std::ptr::from_ref(state)));
            child.clone()
        },
    )
}

#[test]
fn state_search_finds_nearest_and_root_state_within_the_boundary() {
    type StateHandle = Option<incular_widgets::MountedState<AppState>>;
    for (outer, inner) in [(true, false), (true, true), (false, false)] {
        let mounted = Rc::new(RefCell::new(Vec::new()));
        let found = Rc::new(RefCell::new(None::<[StateHandle; 4]>));
        let target: Widget = Builder::new({
            let found = found.clone();
            move |context| {
                *found.borrow_mut() = Some([
                    context.find_ancestor_state(),
                    context.find_root_ancestor_state(),
                    LookupBoundary::find_ancestor_state(context),
                    LookupBoundary::find_root_ancestor_state(context),
                ]);
                SizedBox::shrink().into()
            }
        })
        .into();
        let target = if inner {
            mounted_box(2, &mounted, mounted_box(3, &mounted, target))
        } else {
            target
        };
        let bounded = if outer {
            keyed_boundary(31, target)
        } else {
            target
        };
        let scene = if outer {
            mounted_box(1, &mounted, bounded)
        } else {
            bounded
        };
        let mut tree = WidgetTree::new();
        tree.mount(scene).unwrap();
        frame(&mut tree);
        let found = found.borrow();
        let found = found.as_ref().unwrap();
        let expected = match (outer, inner) {
            (true, true) => [Some(3), Some(1), Some(3), Some(2)],
            (true, false) => [Some(1), Some(1), None, None],
            _ => [None, None, None, None],
        };
        for (result, tag) in found.iter().zip(expected) {
            assert_eq!(result.as_ref().map(|state| state.value().0), tag);
            if let (Some(result), Some(tag)) = (result, tag) {
                let mounted = mounted.borrow();
                let (_, expected_address) =
                    mounted.iter().find(|(owner, _)| *owner == tag).unwrap();
                assert_eq!(*expected_address, std::ptr::from_ref(result.value()));
            }
        }
        if let (Some(plain), Some(bounded)) = (&found[0], &found[2]) {
            assert!(plain.same_state(bounded));
        }
    }
}

#[test]
fn render_search_compares_actual_retained_render_identities() {
    use incular_widgets::{
        Padding,
        internal::{Key, RenderKind},
    };
    for (outer, inner) in [(true, false), (true, true), (false, false)] {
        let pad = |key, child| Widget::from(Padding::zero(child)).with_key(Key::Value(key));
        let target_key = Key::Value(43);
        let result = Rc::new(RefCell::new(None));
        let target = Widget::from(Builder::new({
            let result = result.clone();
            move |context| {
                let padding = |kind: &RenderKind| matches!(kind, RenderKind::Padding { .. });
                *result.borrow_mut() = Some((
                    context.find_ancestor_render_object(padding),
                    LookupBoundary::find_ancestor_render_object(context, padding),
                ));
                SizedBox::shrink().into()
            }
        }))
        .with_key(target_key.clone());
        let target = if inner {
            pad(42, pad(44, target))
        } else {
            target
        };
        let bounded = if outer {
            keyed_boundary(45, target)
        } else {
            target
        };
        let scene = if outer { pad(41, bounded) } else { bounded };
        let mut tree = WidgetTree::new();
        tree.mount(scene).unwrap();
        frame(&mut tree);
        assert!(tree.element_with_key(&target_key).is_some());
        let render = |key| {
            tree.element_with_key(&Key::Value(key))
                .and_then(|id| tree.render_id(id))
        };
        let (plain, bounded) = result.borrow().unwrap();
        assert_eq!(plain, render(44).or(render(41)));
        assert_eq!(bounded, render(44));
    }
}

#[cfg(debug_assertions)]
#[test]
fn state_and_render_diagnostics_distinguish_hidden_matches_from_missing_matches() {
    use incular_widgets::{
        Padding,
        internal::{Key, RenderKind},
    };
    for (has_boundary, outer, inner, expected) in [
        (true, true, false, true),
        (true, true, true, false),
        (false, true, false, false),
        (false, false, false, false),
    ] {
        let mounted = Rc::new(RefCell::new(Vec::new()));
        let pair = |tag, child| mounted_box(tag, &mounted, Padding::zero(child));
        let target = Widget::from(SizedBox::shrink()).with_key(Key::Value(51));
        let inner = if inner { pair(2, target) } else { target };
        let fenced = if has_boundary {
            keyed_boundary(52, inner)
        } else {
            inner
        };
        let scene = if outer { pair(1, fenced) } else { fenced };
        let mut tree = WidgetTree::new();
        tree.mount(scene).unwrap();
        frame(&mut tree);
        let target = tree.element_with_key(&Key::Value(51)).unwrap();
        let hidden = tree
            .with_element_context(target, |context| {
                (
                    LookupBoundary::debug_is_hiding_ancestor_state::<AppState>(context),
                    LookupBoundary::debug_is_hiding_ancestor_render_object(context, |kind| {
                        matches!(kind, RenderKind::Padding { .. })
                    }),
                )
            })
            .unwrap();
        assert_eq!(hidden, (expected, expected));
    }
}

#[test]
fn tracked_missing_values_run_again_on_global_moves_but_plain_reads_do_not() {
    use incular_widgets::{DependencyEffect, Padding, internal::Key};
    for behind_boundary in [true, false] {
        for subscribe in [true, false] {
            let log = Rc::new(RefCell::new(Vec::new()));
            let key = GlobalKey::new();
            let observer = Widget::from(DependencyEffect::new(SizedBox::shrink(), {
                let log = log.clone();
                move |context| {
                    let value = if subscribe {
                        LookupBoundary::depend_on::<Scope>(context)
                    } else {
                        LookupBoundary::provider::<Scope>(context).map(|scope| *scope.value())
                    };
                    log.borrow_mut().push(value);
                }
            }))
            .with_key(Key::from(key));
            let mut tree = WidgetTree::new();
            let shape = |outer: Option<u32>, inner: Option<u32>, moved| {
                let child = inner.map_or_else(
                    || observer.clone(),
                    |value| Widget::environment_scope(Scope(value), observer.clone()),
                );
                let child = if behind_boundary {
                    Widget::from(LookupBoundary::new(child))
                } else {
                    child
                };
                let child = outer.map_or_else(
                    || child.clone(),
                    |value| Widget::environment_scope(Scope(value), child.clone()),
                );
                let child = if moved {
                    Widget::from(Padding::zero(child))
                } else {
                    child
                };
                Widget::from(Padding::zero(child))
            };
            let first = behind_boundary.then_some(1);
            let root = tree.mount(shape(first, None, false)).unwrap();
            frame(&mut tree);
            let id = tree.element_with_key(&key.into()).unwrap();
            assert_eq!(&*log.borrow(), &[None]);
            if behind_boundary {
                tree.update(root, shape(Some(2), None, false)).unwrap();
                frame(&mut tree);
                assert_eq!(&*log.borrow(), &[None]);
            }
            tree.update(root, shape(behind_boundary.then_some(2), None, true))
                .unwrap();
            frame(&mut tree);
            assert_eq!(tree.element_with_key(&key.into()), Some(id));
            let expected: &[_] = if subscribe { &[None, None] } else { &[None] };
            assert_eq!(&*log.borrow(), expected);
            let value = if behind_boundary { 4 } else { 6 };
            tree.update(
                root,
                if behind_boundary {
                    shape(Some(2), Some(value), true)
                } else {
                    shape(Some(value), None, true)
                },
            )
            .unwrap();
            frame(&mut tree);
            assert_eq!(tree.element_with_key(&key.into()), Some(id));
            let expected: &[_] = if subscribe {
                &[None, None, Some(Scope(value))]
            } else {
                &[None]
            };
            assert_eq!(&*log.borrow(), expected);
        }
    }
}

#[test]
fn state_widget_and_render_queries_do_not_schedule_a_dependency_effect_on_reparent() {
    use incular_widgets::{
        DependencyEffect, Padding,
        internal::{Key, RenderKind},
    };
    let seen = Rc::new(RefCell::new(0));
    let states = Rc::new(RefCell::new(Vec::new()));
    let effect = Widget::from(DependencyEffect::new(SizedBox::shrink(), {
        let seen = seen.clone();
        move |context| {
            *seen.borrow_mut() += 1;
            let padded = |widget: &Widget| widget.debug_type_name() == "Padding";
            let any_padding = |kind: &RenderKind| matches!(kind, RenderKind::Padding { .. });
            let plain_widget = context.find_ancestor_widget(padded).map(|(id, _)| id);
            let bounded_widget =
                LookupBoundary::find_ancestor_widget(context, padded).map(|(id, _)| id);
            assert!(plain_widget.is_some());
            assert_eq!(plain_widget, bounded_widget);
            assert!(LookupBoundary::find_ancestor_widget(context, |_| false).is_none());
            let plain = context.find_ancestor_state::<AppState>().unwrap();
            let local = LookupBoundary::find_ancestor_state::<AppState>(context).unwrap();
            assert!(plain.same_state(&local));
            let plain = context.find_root_ancestor_state::<AppState>().unwrap();
            let local = LookupBoundary::find_root_ancestor_state::<AppState>(context).unwrap();
            assert!(plain.same_state(&local));
            assert!(LookupBoundary::find_ancestor_state::<String>(context).is_none());
            assert!(LookupBoundary::find_root_ancestor_state::<String>(context).is_none());
            let plain = context.find_ancestor_render_object(any_padding);
            let local = LookupBoundary::find_ancestor_render_object(context, any_padding);
            assert!(plain.is_some());
            assert_eq!(plain, local);
            assert!(LookupBoundary::find_ancestor_render_object(context, |_| false).is_none());
        }
    }))
    .with_key(Key::from(GlobalKey::new()));
    let key = effect.key().unwrap().clone();
    let subtree: Widget =
        LookupBoundary::new(Padding::zero(mounted_box(8, &states, effect))).into();
    let mut tree = WidgetTree::new();
    let root = tree.mount(Padding::zero(subtree.clone()).into()).unwrap();
    frame(&mut tree);
    assert_eq!(*seen.borrow(), 1);
    let retained = tree.element_with_key(&key).unwrap();
    tree.update(root, Padding::zero(Padding::zero(subtree)).into())
        .unwrap();
    frame(&mut tree);
    assert_eq!(tree.element_with_key(&key), Some(retained));
    assert_eq!(*seen.borrow(), 1);
}
