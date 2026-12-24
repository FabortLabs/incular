//! Mounted Flutter 3.50.0 Navigator result completion on route removal.
use incular_config::Constraints;
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size,
};
use incular_navigation::{Navigator, PendingRoute, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Center, GestureDetector, HitTestBehavior, SizedBox, TapRegionSurface, Widget, internal::Key,
};
use std::{
    cell::RefCell,
    future::Future,
    rc::Rc,
    task::{Context, Poll, Waker},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

struct Host {
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
}

impl Host {
    fn new(navigator: &Navigator) -> Self {
        Self::with_outside_focus(navigator, None)
    }

    fn with_outside_focus(
        navigator: &Navigator,
        outside: Option<incular_widgets::FocusScopeNode>,
    ) -> Self {
        use incular_widgets::{Column, Expanded, FocusScope};
        let mut runtime = Runtime::new(TapRegionSurface::new(SizedBox::shrink()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            navigator,
            &runtime.spawner().scope(),
        )));
        let mounted = outlet.clone();
        let root = runtime.tree().root().unwrap();
        runtime
            .register_builder(root, move || {
                let outlet = mounted.borrow().widget();
                let child = if let Some(outside) = &outside {
                    Widget::from(Column::new([
                        Widget::from(FocusScope::new(SizedBox::square(15.)).node(outside.clone())),
                        Widget::from(Expanded::new(outlet)),
                    ]))
                } else {
                    outlet
                };
                TapRegionSurface::new(SizedBox::from_size(VIEW).child(child)).into()
            })
            .unwrap();
        runtime.run_frame(Constraints::tight(VIEW)).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        Self { runtime, outlet }
    }

    fn frame(&mut self) {
        RouteOutlet::present_frame(&self.outlet, &mut self.runtime, Constraints::tight(VIEW))
            .unwrap();
    }

    fn tap(&mut self, name: &'static str) {
        tap_mounted(&mut self.runtime, name);
    }
}

fn tap_mounted(runtime: &mut Runtime, name: &'static str) {
    let id = runtime.tree().element_with_key(&Key::from(name)).unwrap();
    let rect = runtime.tree().element_bounds(id).unwrap();
    let position = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
    for (phase, buttons) in [
        (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
        (PointerPhase::Up, 0),
    ] {
        let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 1,
            kind: PointerDeviceKind::Touch,
            buttons,
            button: Some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::EMPTY,
            phase,
            position,
        });
    }
}

fn page(name: &'static str, action: impl Fn() + 'static) -> Route {
    let gesture = GestureDetector::new(SizedBox::square(120.))
        .behavior(HitTestBehavior::Opaque)
        .on_tap(action);
    Route::new(
        name,
        Center::new(Widget::from(gesture).with_key(Key::from(name))),
    )
}

#[test]
fn removing_the_awaited_route_completes_its_caller_with_the_supplied_result() {
    let navigator = Navigator::new();
    let captured = Rc::new(RefCell::new(None::<PendingRoute<String>>));
    let root = navigator.push(page("/", {
        let navigator = navigator.clone();
        let captured = captured.clone();
        move || *captured.borrow_mut() = Some(navigator.push_with_result(page("/A", || {})))
    }));
    let mut host = Host::new(&navigator);
    host.frame();
    host.tap("/");
    host.frame();
    let current = captured
        .borrow_mut()
        .take()
        .expect("real tap pushed the awaited route");
    assert_eq!(navigator.current().unwrap().id, current.id());
    let mut call = std::pin::pin!(current.wait());
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(call.as_mut().poll(&mut context), Poll::Pending);
    assert!(
        navigator
            .remove_route_with_result(current.id(), "B".to_owned())
            .is_ok()
    );
    assert_eq!(
        call.as_mut().poll(&mut context),
        Poll::Ready(Some("B".to_owned()))
    );
    assert_eq!(navigator.current().unwrap().name, "/");
    host.frame();
    assert!(
        host.runtime
            .tree()
            .element_with_key(&Key::from("/"))
            .is_some()
    );
    let _ = navigator.remove_route(root);
}

#[test]
fn removing_the_route_below_a_new_top_completes_only_the_lower_caller() {
    let navigator = Navigator::new();
    let lower = Rc::new(RefCell::new(None::<PendingRoute<String>>));
    let upper = Rc::new(RefCell::new(None::<PendingRoute<String>>));
    let root = navigator.push(page("/", {
        let navigator = navigator.clone();
        let lower = lower.clone();
        let upper = upper.clone();
        move || {
            let nested = navigator.clone();
            let upper = upper.clone();
            *lower.borrow_mut() = Some(navigator.push_with_result(page("/A", move || {
                *upper.borrow_mut() = Some(nested.push_with_result(page("/B", || {})));
            })));
        }
    }));
    let mut host = Host::new(&navigator);
    host.frame();
    host.tap("/");
    host.frame();
    let lower = lower.borrow_mut().take().expect("tap mounted /A");
    let mut lower_call = std::pin::pin!(lower.wait());
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(lower_call.as_mut().poll(&mut context), Poll::Pending);

    host.tap("/A");
    let upper = upper.borrow_mut().take().expect("tap pushed /B");
    // Like the original, remove /A before pumping the newly pushed top.
    assert!(
        navigator
            .remove_route_below_with_result(upper.id(), "A".to_owned())
            .is_ok()
    );
    assert_eq!(
        lower_call.as_mut().poll(&mut context),
        Poll::Ready(Some("A".to_owned()))
    );
    assert!(!upper.is_complete());
    assert_eq!(navigator.current().unwrap().id, upper.id());
    host.frame();
    assert!(
        host.runtime
            .tree()
            .element_with_key(&Key::from("/B"))
            .is_some()
    );
    let _ = navigator.remove_route(root);
}

#[test]
fn replacing_the_awaited_route_completes_it_with_no_value() {
    for restorable in [false, true] {
        verify_replace_result(restorable);
    }
}

fn verify_replace_result(restorable: bool) {
    use incular_navigation::{Page, RestorableRoute, RouteRegistry};
    let navigator = Navigator::new();
    let captured = Rc::new(RefCell::new(None::<PendingRoute<String>>));
    let root = navigator.push(page("/", {
        let navigator = navigator.clone();
        let captured = captured.clone();
        move || *captured.borrow_mut() = Some(navigator.push_with_result(page("/A", || {})))
    }));
    let mut host = Host::new(&navigator);
    host.frame();
    host.tap("/");
    host.frame();
    let pending = captured.borrow_mut().take().expect("tap mounted /A");
    let mut completion = std::pin::pin!(pending.wait());
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(completion.as_mut().poll(&mut context), Poll::Pending);
    if restorable {
        let registry = RouteRegistry::new();
        let id = registry
            .register_restorable("replacement", |_| {
                Ok(Page::new("/B", page("/B", || {}).child))
            })
            .unwrap();
        let recipe = RestorableRoute::new(id, serde_json::Value::Null);
        assert!(
            registry
                .replace_restorable(&navigator, pending.id(), recipe.clone())
                .unwrap()
                .is_some()
        );
        assert_eq!(navigator.current_restorable_route(), Some(recipe));
    } else {
        let previous = navigator
            .replace_route(pending.id(), page("/B", || {}))
            .unwrap();
        assert_eq!(previous.id, pending.id());
    }
    assert_eq!(completion.as_mut().poll(&mut context), Poll::Ready(None));
    assert_eq!(navigator.current().unwrap().name, "/B");
    host.frame();
    assert!(
        host.runtime
            .tree()
            .element_with_key(&Key::from("/B"))
            .is_some()
    );
    let _ = navigator.remove_route(root);
}

#[test]
fn bulk_removal_resolves_both_retired_callers_for_direct_and_registered_pushes() {
    use incular_navigation::{Page, RestorableRoute, RouteRegistry};
    enum Source {
        Direct,
        Named,
        RestorablePage,
        RestorableFactory,
    }
    for source in [
        Source::Direct,
        Source::Named,
        Source::RestorablePage,
        Source::RestorableFactory,
    ] {
        let navigator = Navigator::new();
        let routes = RouteRegistry::new();
        let lower = Rc::new(RefCell::new(None::<PendingRoute<String>>));
        let upper = Rc::new(RefCell::new(None::<PendingRoute<String>>));

        let make_page = |name| Page::new(name, page(name, || {}).child);
        routes.register("/B", move || make_page("/B"));
        routes.register("/C", move || make_page("/C"));
        routes.register("/A", {
            let child_routes = routes.clone();
            let nested_navigator = navigator.clone();
            let upper = upper.clone();
            move || {
                let child_routes = child_routes.clone();
                let nested_navigator = nested_navigator.clone();
                let upper = upper.clone();
                Page::new(
                    "/A",
                    page("/A", move || {
                        *upper.borrow_mut() =
                            child_routes.navigate_with_result(&nested_navigator, "/B");
                    })
                    .child,
                )
            }
        });
        let root = navigator.push(page("/", {
            let navigator = navigator.clone();
            let routes = routes.clone();
            let lower = lower.clone();
            move || *lower.borrow_mut() = routes.navigate_with_result(&navigator, "/A")
        }));

        let mut host = Host::new(&navigator);
        host.frame();
        host.tap("/");
        host.frame();
        host.tap("/A");
        let lower = lower.borrow_mut().take().expect("tap pushed /A");
        let upper = upper.borrow_mut().take().expect("tap pushed /B");
        let mut a = std::pin::pin!(lower.wait());
        let mut b = std::pin::pin!(upper.wait());
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(a.as_mut().poll(&mut context), Poll::Pending);
        assert_eq!(b.as_mut().poll(&mut context), Poll::Pending);
        let at_start = |route: &Route| route.settings.name() == "/";
        let current = match source {
            Source::Direct => navigator.push_and_remove_until(page("/C", || {}), at_start),
            Source::Named => routes
                .navigate_and_remove_until(&navigator, "/C", at_start)
                .unwrap(),
            Source::RestorablePage | Source::RestorableFactory => {
                let id = if matches!(source, Source::RestorablePage) {
                    routes
                        .register_restorable("/C", |_| Ok(Page::new("/C", page("/C", || {}).child)))
                        .unwrap()
                } else {
                    routes
                        .register_restorable_route("buildC", |_| Ok(page("/C", || {})))
                        .unwrap()
                };
                let data = serde_json::json!({"from": "bulk"});
                let recipe = RestorableRoute::new(id, data.clone());
                let entry = routes
                    .navigate_restorable_and_remove_until(&navigator, recipe, at_start)
                    .unwrap();
                assert_eq!(
                    navigator.current_restorable_route().unwrap().arguments,
                    data
                );
                entry
            }
        };
        assert_eq!(a.as_mut().poll(&mut context), Poll::Ready(None));
        assert_eq!(b.as_mut().poll(&mut context), Poll::Ready(None));
        let stack = navigator.routes();
        assert_eq!(
            stack.iter().map(|route| route.id).collect::<Vec<_>>(),
            [root, current]
        );
        host.frame();
        assert!(
            host.runtime
                .tree()
                .element_with_key(&Key::from("/C"))
                .is_some()
        );
        let _ = navigator.remove_route(root);
        // The builder itself owns a registry clone, so release the declaration.
        routes.register("/A", move || make_page("/A"));
    }
}

#[test]
fn pop_until_sends_the_supplied_value_only_to_the_last_popped_route() {
    for has_local_history in [false, true] {
        verify_pop_until_result(has_local_history);
    }
}

fn verify_pop_until_result(has_local_history: bool) {
    use incular_navigation::{LocalHistoryEntry, PopResult};
    use std::cell::Cell;
    let local_removed = Rc::new(Cell::new(0));
    let history = LocalHistoryEntry::new({
        let local_removed = local_removed.clone();
        move || local_removed.set(local_removed.get() + 1)
    });
    let navigator = Navigator::new();
    let lower = Rc::new(RefCell::new(None::<PendingRoute<bool>>));
    let upper = Rc::new(RefCell::new(None::<PendingRoute<bool>>));
    let root = navigator.push(page("/", {
        let navigator = navigator.clone();
        let lower = lower.clone();
        let upper = upper.clone();
        let history = history.clone();
        move || {
            if has_local_history {
                let current = navigator.current().unwrap().id;
                assert!(navigator.add_local_history_entry(current, history.clone()));
            }
            let navigator_for_a = navigator.clone();
            let upper = upper.clone();
            *lower.borrow_mut() = Some(navigator.push_with_result(page("/A", move || {
                let navigator_for_b = navigator_for_a.clone();
                *upper.borrow_mut() =
                    Some(navigator_for_a.push_with_result(page("/B", move || {
                        assert_eq!(
                            navigator_for_b.pop_until_with_result(|route| route.name == "/", true),
                            None
                        );
                    })));
            })));
        }
    }));
    let mut host = Host::new(&navigator);
    host.frame();
    host.tap("/");
    host.frame();
    host.tap("/A");
    host.frame();
    let lower = lower.borrow_mut().take().unwrap();
    let upper = upper.borrow_mut().take().unwrap();
    let (mut a, mut b) = (Box::pin(lower.wait()), Box::pin(upper.wait()));
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(a.as_mut().poll(&mut context), Poll::Pending);
    assert_eq!(b.as_mut().poll(&mut context), Poll::Pending);
    host.tap("/B");
    assert_eq!(a.as_mut().poll(&mut context), Poll::Ready(Some(true)));
    assert_eq!(b.as_mut().poll(&mut context), Poll::Ready(None));
    assert_eq!(navigator.current().unwrap().id, root);
    host.frame();
    assert!(
        host.runtime
            .tree()
            .element_with_key(&Key::from("/"))
            .is_some()
    );
    assert_eq!(history.is_attached(), has_local_history);
    assert_eq!(local_removed.get(), 0);
    if has_local_history {
        assert!(navigator.can_pop());
        assert!(matches!(navigator.maybe_pop(), PopResult::HandledLocally));
        assert_eq!(navigator.current().unwrap().id, root);
        assert!(!history.is_attached());
        assert_eq!(local_removed.get(), 1);
    }
    let _ = navigator.remove_route(root);
}

#[test]
fn disposing_a_route_child_removes_its_local_history_only_if_registered() {
    use incular_navigation::{LocalHistoryEntry, ModalRoute};
    use incular_widgets::Builder;
    use std::cell::Cell;
    for registered in [false, true] {
        let child_live = Rc::new(Cell::new(true));
        let revision = Rc::new(Cell::new(0));
        let callbacks = Rc::new(Cell::new(0));
        let disposal_result = Rc::new(Cell::new(None));
        let captured_route = Rc::new(RefCell::new(None::<ModalRoute>));
        let entry = LocalHistoryEntry::new({
            let callbacks = callbacks.clone();
            move || callbacks.set(callbacks.get() + 1)
        });
        let child = Widget::from(Builder::new({
            let captured_route = captured_route.clone();
            move |context| {
                *captured_route.borrow_mut() = ModalRoute::of(context);
                SizedBox::square(20.).into()
            }
        }))
        .observe_retained_mount({
            let entry = entry.clone();
            let disposal_result = disposal_result.clone();
            move |mounted| {
                if !mounted {
                    disposal_result.set(Some(entry.remove()));
                }
            }
        })
        .with_key(Key::from("temporarily mounted child"));
        let route = Route::new(
            "/",
            Widget::stateful_builder(revision.clone(), {
                let child_live = child_live.clone();
                move |_| {
                    if child_live.get() {
                        child.clone()
                    } else {
                        Widget::from(SizedBox::square(30.)).with_key(Key::from("replacement"))
                    }
                }
            }),
        );

        let navigator = Navigator::new();
        let root = navigator.push(route);
        let mut host = Host::new(&navigator);
        host.frame();
        let route = captured_route
            .borrow_mut()
            .take()
            .expect("mounted child finds its route");
        assert!(route.is_current());
        if registered {
            assert!(route.add_local_history_entry(entry.clone()));
        }
        host.frame();
        assert_eq!(route.will_handle_pop_internally(), registered);
        child_live.set(false);
        revision.set(1);
        host.frame();
        host.frame();
        assert!(
            host.runtime
                .tree()
                .element_with_key(&Key::from("replacement"))
                .is_some()
        );
        assert_eq!(disposal_result.get(), Some(registered));
        assert_eq!(callbacks.get(), usize::from(registered));
        assert!(!entry.is_attached());
        assert!(route.is_current() && !route.can_pop());
        let _ = captured_route.borrow_mut().take();
        let _ = navigator.remove_route(root);
    }
}

#[test]
fn declarative_pop_drains_the_exiting_pages_local_entries() {
    use incular_navigation::{LocalHistoryEntry, Page, PopDecision};
    for count in [1, 2] {
        let navigator = Navigator::new();
        let first = Page::new("/", page("/", || {}).child);
        let second = Page::new("/B", page("/B", || {}).child);
        navigator.set_pages([first.clone(), second]).unwrap();
        let root = navigator.routes()[0].id;
        let previous = navigator.current().unwrap().id;
        let lifetime = navigator.lifetime_of(previous).unwrap();
        let history = Rc::new(RefCell::new(Vec::new()));
        for i in 0..count {
            let history = history.clone();
            assert!(navigator.add_local_history_entry(
                previous,
                LocalHistoryEntry::new(move || {
                    history.borrow_mut().push(i);
                })
            ));
        }
        let mut host = Host::new(&navigator);
        host.frame();
        assert!(navigator.will_handle_pop_internally(previous));
        navigator.set_pop_guard(|_| PopDecision::Deny);
        navigator.set_pages([first]).unwrap();
        host.frame();
        assert_eq!(&*history.borrow(), &(0..count).rev().collect::<Vec<_>>());
        assert!(!lifetime.is_live());
        assert_eq!(navigator.current().unwrap().id, root);
        assert!(
            host.runtime
                .tree()
                .element_with_key(&Key::from("/"))
                .is_some()
        );
    }
}

#[test]
fn navigator_focus_policy_applies_on_push_and_replacement_but_not_pop_or_local_history() {
    use incular_navigation::LocalHistoryEntry;
    use incular_widgets::FocusScopeNode;
    for request in [true, false] {
        let navigator = Navigator::new();
        if !request {
            navigator.set_request_focus(false);
        }
        assert_eq!(navigator.request_focus(), request);
        let focus = FocusScopeNode::new();
        navigator.push(page("/", || {}));
        let mut host = Host::with_outside_focus(&navigator, Some(focus.clone()));
        host.frame();
        assert!(!focus.has_focus());
        assert!(
            host.runtime
                .tree()
                .element_with_key(&Key::from("/"))
                .is_some()
        );
        assert!(
            host.runtime
                .tree()
                .element_with_key(&Key::from("/B"))
                .is_none()
        );

        focus.request_scope_focus();
        host.frame();
        assert!(focus.has_focus());
        let second = navigator.push(page("/B", || {}));
        host.frame();
        assert_eq!(navigator.current().unwrap().id, second);
        assert!(
            host.runtime
                .tree()
                .element_with_key(&Key::from("/"))
                .is_some()
        );
        assert!(
            host.runtime
                .tree()
                .element_with_key(&Key::from("/B"))
                .is_some()
        );
        assert_eq!(focus.has_focus(), !request);
        if request {
            let active = host
                .runtime
                .focused_element()
                .expect("the incoming scope takes focus");
            let scope = host
                .runtime
                .tree()
                .focus_node_at(active)
                .and_then(|node| node.scope_owner())
                .unwrap();
            assert!(scope.has_primary_focus());
        }

        focus.request_scope_focus();
        host.frame();
        assert!(focus.has_focus());
        assert_eq!(navigator.pop().unwrap().id, second);
        host.frame();
        assert_eq!(navigator.current().unwrap().name, "/");
        assert!(
            host.runtime
                .tree()
                .element_with_key(&Key::from("/"))
                .is_some()
        );
        assert!(
            host.runtime
                .tree()
                .element_with_key(&Key::from("/B"))
                .is_none()
        );
        assert!(focus.has_focus());

        assert!(navigator.replace(page("/B", || {})).is_some());
        host.frame();
        assert_eq!(navigator.current().unwrap().name, "/B");
        assert!(
            host.runtime
                .tree()
                .element_with_key(&Key::from("/"))
                .is_none()
        );
        assert!(
            host.runtime
                .tree()
                .element_with_key(&Key::from("/B"))
                .is_some()
        );
        assert_eq!(focus.has_focus(), !request);
        if request {
            let active = host
                .runtime
                .focused_element()
                .expect("the incoming scope takes focus");
            let scope = host
                .runtime
                .tree()
                .focus_node_at(active)
                .and_then(|node| node.scope_owner())
                .unwrap();
            assert!(scope.has_primary_focus());
        }

        focus.request_scope_focus();
        host.frame();
        assert!(focus.has_focus());
        let current = navigator.current().unwrap().id;
        assert!(navigator.add_local_history_entry(current, LocalHistoryEntry::default()));
        host.frame();
        assert!(focus.has_focus());
    }
}

#[test]
fn changing_navigator_focus_config_does_not_move_focus_and_route_override_wins() {
    use incular_widgets::FocusScopeNode;
    let navigator = Navigator::new();
    let focus = FocusScopeNode::new();
    let root = navigator.push(page("/", || {}));
    let mut host = Host::with_outside_focus(&navigator, Some(focus.clone()));
    host.frame();
    focus.request_scope_focus();
    host.frame();
    assert!(focus.has_focus());

    navigator.set_request_focus(false);
    host.frame();
    assert_eq!(navigator.current().unwrap().id, root);
    assert!(focus.has_focus());
    let neutral = navigator.push(page("/neutral", || {}));
    host.frame();
    assert_eq!(navigator.current().unwrap().id, neutral);
    assert!(focus.has_focus());

    let explicit = navigator.push(page("/override", || {}).request_focus(true));
    host.frame();
    assert_eq!(navigator.current().unwrap().id, explicit);
    assert!(!focus.has_focus());
}

#[test]
fn a_mounted_route_can_supply_a_result_after_local_back() {
    use incular_navigation::{LocalHistoryEntry, PopResult};
    use std::cell::Cell;
    let navigator = Navigator::new();
    let root = navigator.push(page("/", || {}));
    let fallback = Rc::new(Cell::new("initial"));
    let calls = Rc::new(Cell::new(0));
    let pending = navigator.push_with_result_or_else(
        page("/result", {
            let fallback = fallback.clone();
            move || fallback.set("updated by the mounted route")
        }),
        {
            let fallback = fallback.clone();
            let calls = calls.clone();
            move || {
                calls.set(calls.get() + 1);
                Some(fallback.get())
            }
        },
    );
    let mut host = Host::new(&navigator);
    host.frame();
    let mut result = std::pin::pin!(pending.wait());
    let mut context = Context::from_waker(Waker::noop());
    assert_eq!(result.as_mut().poll(&mut context), Poll::Pending);
    host.tap("/result");
    assert!(navigator.add_local_history_entry(pending.id(), LocalHistoryEntry::default()));
    assert!(matches!(navigator.maybe_pop(), PopResult::HandledLocally));
    host.frame();
    assert_eq!(calls.get(), 0);
    assert_eq!(result.as_mut().poll(&mut context), Poll::Pending);
    assert!(navigator.remove_route(pending.id()).is_some());
    assert_eq!(
        result.as_mut().poll(&mut context),
        Poll::Ready(Some("updated by the mounted route"))
    );
    assert_eq!(calls.get(), 1);
    assert_eq!(navigator.current().unwrap().id, root);
}

#[test]
fn a_lookup_triggered_outside_navigation_reports_the_missing_ancestor() {
    use std::cell::Cell;
    let revision = Rc::new(Cell::new(0));
    let message = Rc::new(RefCell::new(None));
    let root = Widget::stateful_builder(revision.clone(), {
        let message = message.clone();
        move |context| {
            if revision.get() != 0 {
                assert!(Navigator::maybe_of(context).is_none());
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    Navigator::of(context)
                }));
                let diagnostic = match result {
                    Ok(_) => panic!("a navigator was found without an outlet"),
                    Err(error) => error
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| {
                            error
                                .downcast_ref::<&'static str>()
                                .map(|msg| (*msg).to_owned())
                        })
                        .unwrap(),
                };
                *message.borrow_mut() = Some(diagnostic);
            }
            let revision = revision.clone();
            page("outside", move || revision.set(1)).child
        }
    });
    let mut runtime = Runtime::new(root).unwrap();
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    assert!(message.borrow().is_none());
    tap_mounted(&mut runtime, "outside");
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    assert!(message.borrow().as_deref().unwrap().starts_with(
        "Navigator operation requested with a context that does not include a Navigator."
    ));
}

#[test]
fn nearest_and_root_navigator_lookups_target_different_mounted_outlets() {
    use incular_widgets::{Builder, Column};
    let outer = Navigator::new();
    let inner = Navigator::new();
    let mut host = Host::new(&outer);
    let inner_outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &inner,
        &host.runtime.spawner().scope(),
    )));
    inner.push(Route::new(
        "start",
        Builder::new(|context| {
            let nearest = Navigator::of(context);
            page("Next", move || {
                nearest.push(Route::new(
                    "inside",
                    Builder::new(|context| {
                        let root = Navigator::root_of(context);
                        page("Inner page", move || {
                            root.push(Route::new(
                                "dialog",
                                Widget::from(SizedBox::square(80.)).with_key(Key::from("Dialog")),
                            ));
                        })
                        .child
                    }),
                ));
            })
            .child
        }),
    ));

    let home = outer.push(Route::new(
        "/",
        Column::new([
            Widget::from(SizedBox::new().height(300.)).with_key(Key::from("Root page")),
            Widget::from(
                SizedBox::new()
                    .height(300.)
                    .child(RouteOutlet::nested_widget(&inner_outlet)),
            ),
        ]),
    ));
    host.frame();
    RouteOutlet::attach_nested(&host.outlet, &inner_outlet).unwrap();
    host.frame();

    host.tap("Next");
    host.frame();
    assert_eq!(outer.current().unwrap().id, home);
    let inside = inner.current().unwrap().id;
    let y = |host: &Host, key: &'static str| {
        let tree = host.runtime.tree();
        let id = tree.element_with_key(&Key::from(key)).unwrap();
        tree.element_bounds(id).unwrap().origin.y
    };
    assert_eq!(y(&host, "Root page"), 0.);
    assert!(y(&host, "Inner page") > 300.);

    host.tap("Inner page");
    host.frame();
    assert_eq!(outer.current().unwrap().name, "dialog");
    assert_eq!(inner.current().unwrap().id, inside);
    assert_eq!(y(&host, "Dialog"), 0.);

    for route in inner.routes() {
        let _ = inner.remove_route(route.id);
    }
    for route in outer.routes() {
        let _ = outer.remove_route(route.id);
    }
}

#[test]
fn navigator_clip_policy_repaints_overflow_without_replacing_routes() {
    use incular_config::Clip;
    use incular_core::{Color, Transform};
    use incular_navigation::OverlayEntry;
    use incular_rendering::{DisplayList, PaintCommand};
    use incular_widgets::{Positioned, Stack};

    // This scene contains two opaque fills, translations, and rectangular
    // clips. Inspect the actual retained paint at interior sample points.
    fn sample(display: &DisplayList, at: Offset) -> Option<Color> {
        let mut result = None;
        let mut transforms = vec![Transform::IDENTITY];
        let mut clips = Vec::new();
        for command in display.expanded().commands() {
            let current = *transforms.last().unwrap();
            match command {
                PaintCommand::PushTransform { transform } => {
                    transforms.push(current.then(*transform))
                }
                PaintCommand::PopTransform => {
                    transforms.pop();
                }
                PaintCommand::PushClip { rect } => clips.push(current.transform_rect_bbox(*rect)),
                PaintCommand::PopClip => {
                    clips.pop().unwrap();
                }
                PaintCommand::Rect { rect, color } | PaintCommand::HardEdgeRect { rect, color } => {
                    if current.transform_rect_bbox(*rect).contains(at)
                        && clips.iter().all(|clip| clip.contains(at))
                    {
                        result = Some(*color);
                    }
                }
                PaintCommand::PushSurfacePartition { .. } | PaintCommand::PopSurfacePartition => {}
                other => panic!("unexpected retained command in the clip-only scene: {other:?}"),
            }
        }
        result
    }

    let red = Color::rgba(255, 0, 0, 255);
    let navigator = Navigator::new();
    let route = navigator.push(
        Route::new("/overlay", SizedBox::shrink()).overlay([OverlayEntry::new(
            Positioned::new(Widget::box_(Size::new(20., 10.), red))
                .left(-8.)
                .top(12.)
                .width(20.)
                .height(10.),
        )]),
    );
    let area = Size::new(100., 100.);
    let mut runtime = Runtime::new(TapRegionSurface::new(SizedBox::shrink()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    let root = runtime.tree().root().unwrap();
    runtime
        .register_builder(root, {
            let outlet = outlet.clone();
            move || {
                TapRegionSurface::new(Stack::new([
                    Widget::box_(area, Color::WHITE),
                    Widget::from(
                        Positioned::new(outlet.borrow().widget())
                            .left(30.)
                            .top(30.)
                            .width(40.)
                            .height(40.),
                    ),
                ]))
                .into()
            }
        })
        .unwrap();
    runtime.run_frame(Constraints::tight(area)).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    assert_eq!(navigator.clip_behavior(), Clip::HardEdge);
    let colors =
        |display: &DisplayList| [24., 33.].map(|x| sample(display, Offset::new(x + 0.5, 45.5)));
    let first = RouteOutlet::present_frame(&outlet, &mut runtime, Constraints::tight(area))
        .unwrap()
        .0;
    assert_eq!(colors(&first), [Some(Color::WHITE), Some(red)]);

    navigator.set_clip_behavior(Clip::None);
    let second = RouteOutlet::present_frame(&outlet, &mut runtime, Constraints::tight(area))
        .unwrap()
        .0;
    assert_eq!(colors(&second), [Some(red), Some(red)]);
    assert_eq!(navigator.current().unwrap().id, route);
}

#[test]
fn removing_routes_reports_their_live_predecessors_and_reveals_the_right_page() {
    use incular_core::Color;
    use incular_navigation::NavigationEvent;
    use incular_rendering::PaintCommand;
    use incular_widgets::HitTestBehavior;
    let navigator = Navigator::new();
    let make = |name, color, action: Rc<dyn Fn()>| {
        Route::new(
            name,
            Center::new(
                Widget::from(
                    GestureDetector::new(Widget::box_(Size::new(120., 120.), color))
                        .behavior(HitTestBehavior::Opaque)
                        .on_tap(move || action()),
                )
                .with_key(Key::from(name)),
            ),
        )
    };
    let colors = [
        Color::rgba(16, 91, 5, 255),
        Color::rgba(42, 8, 145, 255),
        Color::rgba(170, 52, 13, 255),
    ];
    let root = navigator.push(make(
        "/",
        colors[0],
        Rc::new({
            let navigator = navigator.clone();
            move || {
                let nav = navigator.clone();
                navigator.push(make(
                    "/A",
                    colors[1],
                    Rc::new(move || {
                        nav.push(make("/B", colors[2], Rc::new(|| {})));
                    }),
                ));
            }
        }),
    ));
    let events = Rc::new(RefCell::new(Vec::new()));
    let _observer = navigator.observe({
        let events = events.clone();
        move |event| {
            if let NavigationEvent::Removed { route, previous } = event {
                events
                    .borrow_mut()
                    .push((route.id, previous.map(|route| route.id)));
            }
        }
    });
    let mut host = Host::new(&navigator);
    let check_paints = |host: &mut Host, visible| {
        let (display, _) =
            RouteOutlet::present_frame(&host.outlet, &mut host.runtime, Constraints::tight(VIEW))
                .unwrap();
        let seen: Vec<_> = display
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { color, .. } if colors.contains(color) => Some(*color),
                _ => None,
            })
            .collect();
        assert_eq!(seen, [visible]);
    };
    check_paints(&mut host, colors[0]);
    host.tap("/");
    check_paints(&mut host, colors[1]);
    let a = navigator.current().unwrap().id;
    let a_lifetime = navigator.lifetime_of(a).unwrap();
    host.tap("/A");
    check_paints(&mut host, colors[2]);
    let b = navigator.current().unwrap().id;
    let b_lifetime = navigator.lifetime_of(b).unwrap();
    assert_eq!(
        navigator
            .routes()
            .iter()
            .map(|route| route.id)
            .collect::<Vec<_>>(),
        [root, a, b]
    );
    assert!(a_lifetime.is_live() && b_lifetime.is_live());

    navigator.remove_route(b).unwrap();
    check_paints(&mut host, colors[1]);
    assert!(a_lifetime.is_live() && !b_lifetime.is_live());
    assert_eq!(&*events.borrow(), &[(b, Some(a))]);
    assert_eq!(navigator.current().unwrap().id, a);

    navigator.remove_route(a).unwrap();
    check_paints(&mut host, colors[0]);
    assert!(!a_lifetime.is_live());
    assert_eq!(&*events.borrow(), &[(b, Some(a)), (a, Some(root))]);
    assert_eq!(navigator.current().unwrap().id, root);
    let _ = navigator.remove_route(root);
}

fn named_result_routes() -> (Navigator, incular_navigation::RouteRegistry, Host) {
    use incular_config::TextDirection;
    use incular_navigation::{Page, RouteRegistry};
    use incular_widgets::Text;

    let nav = Navigator::new();
    let routes = RouteRegistry::new();
    nav.push(Route::new(
        "/",
        Text::new("/").text_direction(TextDirection::Ltr),
    ));
    routes.register("/second", || {
        Page::new(
            "/second",
            Text::new("/second").text_direction(TextDirection::Ltr),
        )
    });
    let mut host = Host::new(&nav);
    host.frame();
    (nav, routes, host)
}

fn shows(host: &Host, text: &str) -> bool {
    host.runtime
        .tree()
        .semantics()
        .iter()
        .any(|(_, node)| node.label.as_deref() == Some(text))
}

#[test]
fn a_named_push_can_carry_an_erased_object_result_type() {
    let (nav, routes, mut host) = named_result_routes();
    assert!(shows(&host, "/"));
    let pending = routes
        .navigate_with_result::<Box<dyn std::any::Any>>(&nav, "/second")
        .unwrap();
    host.frame();
    assert_eq!(nav.current().unwrap().id, pending.id());
    assert!(shows(&host, "/second") && !shows(&host, "/"));
}

#[test]
fn named_push_and_named_bulk_push_return_the_new_routes_typed_bool_result() {
    for remove_previous in [false, true] {
        let (nav, routes, mut host) = named_result_routes();
        assert!(shows(&host, "/"));
        let pending = if remove_previous {
            routes
                .navigate_and_remove_until_with_result::<bool>(&nav, "/second", |_| false)
                .unwrap()
        } else {
            routes
                .navigate_with_result::<bool>(&nav, "/second")
                .unwrap()
        };
        host.frame();
        assert_eq!(nav.current().unwrap().id, pending.id());
        assert!(shows(&host, "/second") && !shows(&host, "/"));
        let mut result = std::pin::pin!(pending.wait());
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(result.as_mut().poll(&mut context), Poll::Pending);
        assert_eq!(nav.pop_with_result(true).unwrap().name, "/second");
        host.frame();
        assert_eq!(result.as_mut().poll(&mut context), Poll::Ready(Some(true)));
        assert!(!shows(&host, "/second"));
        assert_eq!(shows(&host, "/"), !remove_previous);
        assert_eq!(nav.routes().len(), usize::from(!remove_previous));
    }
}

fn check_named_pop_and_push<T: 'static>() {
    use incular_config::TextDirection;
    use incular_navigation::{Page, RouteRegistry};
    use incular_widgets::Text;

    fn screen(name: &'static str, on_tap: impl Fn() + 'static) -> Widget {
        let label = Text::new(name).text_direction(TextDirection::Ltr);
        let tap = GestureDetector::new(SizedBox::square(120.).child(label))
            .behavior(HitTestBehavior::Opaque)
            .on_tap(on_tap);
        Center::new(Widget::from(tap).with_key(name)).into()
    }

    let nav = Navigator::new();
    let routes = RouteRegistry::new();
    let old = Rc::new(RefCell::new(None::<PendingRoute<T>>));
    let next = Rc::new(RefCell::new(None::<PendingRoute<T>>));
    routes.register("/B", {
        let nav = nav.clone();
        move || {
            let nav = nav.clone();
            Page::new(
                "/B",
                screen("B", move || {
                    assert_eq!(nav.pop().unwrap().name, "/B");
                }),
            )
        }
    });
    routes.register("/A", {
        let (nav, routes, next) = (nav.clone(), routes.clone(), next.clone());
        move || {
            let (nav, routes, next) = (nav.clone(), routes.clone(), next.clone());
            Page::new(
                "/A",
                screen("A", move || {
                    *next.borrow_mut() = routes.pop_and_navigate_with_result(&nav, "/B");
                }),
            )
        }
    });
    let root = nav.push(Route::new(
        "/",
        screen("/", {
            let (nav, routes, old) = (nav.clone(), routes.clone(), old.clone());
            move || *old.borrow_mut() = routes.navigate_with_result(&nav, "/A")
        }),
    ));
    let mut host = Host::new(&nav);
    host.frame();
    assert!(shows(&host, "/"));
    assert!(!shows(&host, "A") && !shows(&host, "B"));

    host.tap("/");
    host.frame();
    assert!(shows(&host, "A") && !shows(&host, "/"));
    let previous = old.borrow_mut().take().unwrap();
    assert_eq!(nav.current().unwrap().id, previous.id());
    assert!(
        routes
            .pop_and_navigate_with_result::<T>(&nav, "/unregistered")
            .is_none()
    );
    assert_eq!(nav.current().unwrap().id, previous.id());
    assert!(!previous.is_complete());

    host.tap("A");
    host.frame();
    let incoming = next.borrow_mut().take().unwrap();
    assert!(previous.is_complete());
    assert!(!incoming.is_complete());
    assert_eq!(nav.current().unwrap().id, incoming.id());
    assert_eq!(nav.routes()[0].id, root);
    assert!(shows(&host, "B") && !shows(&host, "/") && !shows(&host, "A"));

    host.tap("B");
    host.frame();
    assert!(incoming.is_complete());
    assert!(shows(&host, "/"));
    assert!(!shows(&host, "B"));
    assert_eq!(nav.current().unwrap().id, root);
    let _ = nav.remove_route(root);
    routes.register("/A", || Page::new("/A", SizedBox::shrink()));
}

#[test]
fn a_named_pop_and_push_can_use_an_erased_result_type() {
    check_named_pop_and_push::<Box<dyn std::any::Any>>();
}

#[test]
fn a_named_pop_and_push_can_explicitly_choose_no_result_value() {
    check_named_pop_and_push::<()>();
}

#[test]
fn a_named_replacement_exposes_the_incoming_bool_result() {
    let (nav, routes, mut host) = named_result_routes();
    assert!(shows(&host, "/"));
    let result = routes
        .navigate_replacement_with_result::<bool>(&nav, "/second")
        .unwrap();
    host.frame();
    assert!(!shows(&host, "/") && shows(&host, "/second"));
    assert_eq!(nav.routes().len(), 1);
    assert!(!result.is_complete());
    assert_eq!(nav.pop_with_result(true).unwrap().id, result.id());
    host.frame();
    assert!(result.is_complete());
    assert_eq!(pollster::block_on(result.wait()), Some(true));
    assert!(!shows(&host, "/second"));
}

#[test]
fn named_replacement_completes_the_outgoing_and_incoming_results_independently() {
    use incular_navigation::{Page, RouteRegistry};

    let nav = Navigator::new();
    let routes = RouteRegistry::new();
    let old = Rc::new(RefCell::new(None::<PendingRoute<String>>));
    let next = Rc::new(RefCell::new(None::<PendingRoute<String>>));
    routes.register("/B", {
        let nav = nav.clone();
        move || {
            let nav = nav.clone();
            Page::new(
                "/B",
                page("B", move || {
                    assert!(nav.pop_with_result("B".to_owned()).is_ok());
                })
                .child,
            )
        }
    });
    routes.register("/A", {
        let (nav, routes, next) = (nav.clone(), routes.clone(), next.clone());
        move || {
            let (nav, routes, next) = (nav.clone(), routes.clone(), next.clone());
            Page::new(
                "/A",
                page("A", move || {
                    *next.borrow_mut() = Some(
                        routes
                            .navigate_replacement_with_results(&nav, "/B", "B".to_owned())
                            .unwrap(),
                    );
                })
                .child,
            )
        }
    });
    let root = nav.push(page("/", {
        let (nav, routes, old) = (nav.clone(), routes.clone(), old.clone());
        move || *old.borrow_mut() = routes.navigate_with_result(&nav, "/A")
    }));
    let mut host = Host::new(&nav);
    host.frame();
    host.tap("/");
    host.frame();
    let previous = old.borrow_mut().take().unwrap();
    let rejected = routes.navigate_replacement_with_results::<String, _>(&nav, "/B", 7_u32);
    assert_eq!(rejected.err(), Some(7));
    assert_eq!(nav.current().unwrap().id, previous.id());
    assert!(!previous.is_complete());

    host.tap("A");
    host.frame();
    let incoming = next.borrow_mut().take().unwrap();
    assert_eq!(nav.current().unwrap().id, incoming.id());
    assert!(previous.is_complete());
    assert_eq!(pollster::block_on(previous.wait()), Some("B".to_owned()));
    assert!(!incoming.is_complete());
    host.tap("B");
    host.frame();
    assert_eq!(nav.current().unwrap().id, root);
    assert!(incoming.is_complete());
    assert_eq!(pollster::block_on(incoming.wait()), Some("B".to_owned()));
    let _ = nav.remove_route(root);
    routes.register("/A", || Page::new("/A", SizedBox::shrink()));
}
