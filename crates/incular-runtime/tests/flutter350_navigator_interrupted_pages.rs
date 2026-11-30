//! Flutter 3.50.0 declarative page reconciliation during active transitions.

use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

use incular_animation::{AnimationStatus, DoubleAnimation};
use incular_config::{Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_navigation::{
    NavigationEvent, Navigator, NavigatorObserver, Page, PageKey, PageRouteBuilder, Route, RouteId,
};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Directionality, Stack, Text, Widget, internal::Key};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn page(name: &'static str) -> Page {
    let child = Widget::from(Text::new(name)).with_key(name);
    let transition = PageRouteBuilder::new(name, child.clone())
        .transitions_builder(|_, _, child| child)
        .build()
        .transition;
    Page::new(name, child)
        .key(PageKey::new(name).unwrap())
        .transition(transition)
}

struct Host {
    nav: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    clock: Instant,
}

impl Host {
    fn mount(pages: impl IntoIterator<Item = Page>) -> Self {
        let nav = Navigator::new();
        Self::mount_navigator(nav, pages)
    }

    fn mount_navigator(nav: Navigator, pages: impl IntoIterator<Item = Page>) -> Self {
        nav.set_pages(pages).unwrap();
        let mut runtime = Runtime::new(
            Directionality::new(TextDirection::Ltr, Stack::new(Vec::<Widget>::new())).into(),
        )
        .unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || Directionality::new(TextDirection::Ltr, outlet.borrow().widget()).into()
            })
            .unwrap();
        let clock = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(VIEW), clock)
            .unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let mut host = Self {
            nav,
            runtime,
            outlet,
            clock,
        };
        host.draw(0);
        host
    }

    fn set(&mut self, pages: impl IntoIterator<Item = Page>, micros: u64) {
        self.nav.set_pages(pages).unwrap();
        self.draw(micros);
    }

    fn draw(&mut self, micros: u64) {
        RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            Constraints::tight(VIEW),
            self.clock + Duration::from_micros(micros),
        )
        .unwrap();
        self.runtime.tree().verify_invariants().unwrap();
    }

    fn settle(&mut self, after: u64) {
        self.draw(after);
        self.draw(after + 1_000_000);
        self.draw(after + 1_016_000);
    }

    fn id(&self) -> RouteId {
        self.nav.current().unwrap().id
    }

    fn visible(&self, page: &str) -> usize {
        self.runtime
            .tree()
            .semantics()
            .iter()
            .filter(|(_, node)| node.label.as_deref() == Some(page))
            .count()
    }

    fn mounted(&self, page: &str) -> bool {
        self.runtime
            .tree()
            .element_with_key(&Key::from(page))
            .is_some()
    }
}

fn change_pending_pages(replace: bool) {
    let first = page("page");
    let mut host = Host::mount([first.clone()]);
    assert_eq!(host.visible("page"), 1);
    let root = host.id();
    host.set(
        [first.clone(), page("page1"), page("page2"), page("page3")],
        1,
    );
    host.draw(151);
    let route = host.nav.current().unwrap();
    let progress = route.transition.animation().unwrap().value();
    assert!(progress < 1., "the first top transition is still pending");
    let replacement = if replace {
        vec![first, page("page4"), page("page5"), page("page6")]
    } else {
        vec![first]
    };
    host.set(replacement, 151);
    host.settle(152);
    let top = if replace { "page6" } else { "page" };
    assert_eq!(host.nav.current().unwrap().name, top);
    assert_eq!(host.visible(top), 1);
    assert_eq!(host.nav.routes()[0].id, root);
    for name in ["page1", "page2", "page3"] {
        assert!(!host.mounted(name), "{name} was retired");
    }
}

#[test]
fn queued_intermediate_pages_can_be_replaced_during_the_first_transition() {
    change_pending_pages(true);
}

#[test]
fn queued_intermediate_pages_can_be_removed_back_to_the_root() {
    change_pending_pages(false);
}

#[test]
fn an_in_flight_push_can_be_popped_and_the_entire_stack_replaced() {
    let first = page("initial");
    let mut host = Host::mount([first.clone()]);
    assert_eq!(host.visible("initial"), 1);
    host.set([first, page("push")], 1);
    host.draw(100_001);
    let pushed = host.nav.current().unwrap();
    assert_eq!(host.visible("push"), 1);
    assert!(pushed.transition.animation().unwrap().value() < 1.);
    assert_eq!(host.nav.pop().unwrap().id, pushed.id);
    host.set([page("replace")], 100_002);
    host.settle(100_003);
    assert_eq!(host.visible("replace"), 1);
    assert!(!host.mounted("initial") && !host.mounted("push"));
    assert_eq!(host.nav.routes().len(), 1);
}

#[test]
fn the_same_page_key_can_reenter_before_its_old_pop_finishes() {
    let first = page("initial");
    let second = page("second");
    let mut host = Host::mount([first.clone(), second.clone()]);
    host.settle(1);
    assert_eq!(host.visible("second"), 1);
    let retired = host.id();
    host.set([first.clone()], 1_020_000);
    host.set([first, second], 1_020_001);
    let replacement = host.id();
    assert_ne!(replacement, retired);
    host.settle(1_020_002);
    assert_eq!(host.id(), replacement);
    assert_eq!(host.visible("second"), 1);
    assert_eq!(host.nav.routes().len(), 2);
}

#[test]
fn reapplying_pages_before_the_exit_finishes_keeps_the_root_live() {
    let first = page("initial");
    let mut host = Host::mount([first.clone(), page("second")]);
    host.settle(1);
    assert_eq!(host.visible("second"), 1);
    let root = host.nav.routes()[0].id;
    host.set([first.clone()], 1_020_000);
    host.set([first], 1_020_001);
    host.settle(1_020_002);
    assert_eq!(host.id(), root);
    assert_eq!(host.visible("initial"), 1);
    assert!(!host.mounted("second"));
    assert_eq!(host.nav.routes().len(), 1);
}

#[test]
fn only_the_original_page_and_the_batch_top_are_visible_until_push_finishes() {
    let first = page("home");
    let mut host = Host::mount([first.clone()]);
    assert_eq!(host.visible("home"), 1);
    host.set([first, page("child1"), page("child2")], 1);
    // Tick the newly reconciled route's controller without advancing time.
    host.draw(1);
    let top_id = host.id();

    let visibility = |host: &Host| ["home", "child1", "child2"].map(|name| host.visible(name));
    assert_eq!(visibility(&host), [1, 0, 1]);
    assert!(!host.mounted("child1"));
    host.draw(150_001);
    assert_eq!(visibility(&host), [1, 0, 1]);
    assert!(!host.mounted("child1"));
    assert_eq!(host.id(), top_id);
    host.draw(300_000);
    assert_eq!(
        visibility(&host),
        [1, 0, 1],
        "one microsecond before completion"
    );
    assert!(!host.mounted("child1"));
    host.draw(300_001);
    // Flutter's interpolation run reports completion strictly after its
    // duration. The terminal value can be 1 while the route still pushes.
    assert_eq!(
        host.nav
            .current()
            .unwrap()
            .transition
            .animation()
            .unwrap()
            .value(),
        1.
    );
    assert_eq!(
        visibility(&host),
        [1, 0, 1],
        "the terminal-value frame still pushes"
    );
    assert!(!host.mounted("child1"));
    host.draw(300_002);
    assert_eq!(visibility(&host), [0, 0, 1], "on the completion frame");
    assert!(
        host.mounted("child1"),
        "kept offstage after its deferred add"
    );
    assert_eq!(host.nav.pop().unwrap().name, "child2");
    host.settle(1_200_000);
    assert_eq!(visibility(&host), [0, 1, 0]);
    assert_eq!(host.nav.pop().unwrap().name, "child1");
    host.settle(2_300_000);
    assert_eq!(visibility(&host), [1, 0, 0]);
}

#[test]
fn repeated_same_key_replacements_do_not_duplicate_exiting_routes() {
    let initial = page("initial");
    let second = page("second");
    let mut host = Host::mount([initial.clone()]);
    host.draw(1);
    assert_eq!(host.visible("initial"), 1);
    let initial_id = host.id();
    host.set([second.clone()], 2);
    let first_second = host.id();
    host.draw(3);
    host.set([initial], 4);
    assert_ne!(host.id(), initial_id);
    host.draw(5);
    host.set([second], 6);
    assert_ne!(host.id(), first_second);
    host.settle(7);
    assert_eq!(host.visible("second"), 1);
    assert_eq!(host.visible("initial"), 0);
    assert!(!host.mounted("initial"));
    assert_eq!(host.nav.routes().len(), 1);
}

fn instant_page(name: &'static str) -> Page {
    Page::new(name, Widget::from(Text::new(name)).with_key(name))
}

#[test]
fn declaratively_removing_a_zero_duration_page_reveals_the_original_page_in_one_frame() {
    let first = instant_page("page1");
    let mut host = Host::mount([first.clone(), instant_page("page2")]);
    assert_eq!(host.visible("page2"), 1);
    host.nav
        .set_pop_guard(|_| incular_navigation::PopDecision::Deny);
    host.set([first], 1);
    assert_eq!(host.visible("page1"), 1);
    assert!(!host.mounted("page2"));
}

#[test]
fn popping_a_zero_duration_page_observes_the_departing_and_previous_page_once() {
    use incular_navigation::NavigationEvent;

    let mut host = Host::mount([instant_page("Page 1"), instant_page("Page 2")]);
    let observations = Rc::new(RefCell::new(Vec::new()));
    let nav = host.nav.clone();
    let _subscription = host.nav.observe({
        let observations = observations.clone();
        move |event| {
            if let NavigationEvent::Popped { route, .. } = event {
                observations
                    .borrow_mut()
                    .push((route.name, nav.current().map(|r| r.name)));
            }
        }
    });
    assert_eq!(host.nav.pop().unwrap().name, "Page 2");
    host.draw(1);
    assert_eq!(
        *observations.borrow(),
        [("Page 2".to_owned(), Some("Page 1".to_owned()))]
    );
    assert_eq!(host.visible("Page 1"), 1);
    assert!(!host.mounted("Page 2"));
}

#[test]
fn changing_the_pages_during_a_dialog_pop_completes_the_pageless_result() {
    use incular_navigation::{GeneralDialog, PendingRoute, RouteSettings};

    let open = Rc::new(std::cell::Cell::new(0_u64));
    let pending = Rc::new(RefCell::new(None::<PendingRoute<()>>));
    let mut second = page("second");
    let content = second.child.clone();
    second.child = Widget::stateful_builder(open.clone(), {
        let open = open.clone();
        let pending = pending.clone();
        move |context| {
            if open.get() == 1 && pending.borrow().is_none() {
                let dialog =
                    GeneralDialog::new(Widget::from(Text::new("dialog")).with_key("dialog"))
                        .use_root_navigator(false)
                        .settings(RouteSettings::new("dialog"));
                *pending.borrow_mut() = Some(dialog.show::<()>(context).unwrap());
                open.set(2);
            }
            content.clone()
        }
    });
    let root = page("initial");
    let mut host = Host::mount([root.clone(), second]);
    host.settle(1);
    assert_eq!(host.visible("second"), 1);

    open.set(1);
    host.settle(1_020_016);
    let result = pending.borrow_mut().take().expect("real dialog was pushed");
    assert_eq!(host.nav.current().unwrap().name, "dialog");
    assert_eq!(host.visible("dialog"), 1);
    assert!(!result.is_complete());

    assert_eq!(host.nav.pop().unwrap().name, "dialog");
    host.set([root], 2_040_000);
    host.settle(2_040_001);
    assert!(result.is_complete());
    assert_eq!(host.visible("initial"), 1);
    assert!(!host.mounted("dialog"));
    assert!(!host.mounted("second"));
}

#[test]
fn a_declarative_page_reports_typed_results_on_veto_and_commit() {
    use std::cell::Cell;

    let allow_second = Rc::new(Cell::new(false));
    let allow_third = Rc::new(Cell::new(false));
    let first_calls = Rc::new(RefCell::new(Vec::new()));
    let second_calls = Rc::new(RefCell::new(Vec::new()));
    let third_calls = Rc::new(RefCell::new(Vec::new()));
    let first = instant_page("page1")
        .can_pop(false)
        .on_pop_invoked_with_result({
            let calls = first_calls.clone();
            move |did_pop, value: Option<&i32>| calls.borrow_mut().push((did_pop, value.copied()))
        });
    let second = instant_page("page2")
        .can_pop_when({
            let allow = allow_second.clone();
            move || allow.get()
        })
        .on_pop_invoked_with_result({
            let calls = second_calls.clone();
            move |did_pop, value: Option<&String>| {
                calls.borrow_mut().push((did_pop, value.cloned()))
            }
        });
    let third = instant_page("page3")
        .can_pop_when({
            let allow = allow_third.clone();
            move || allow.get()
        })
        .on_pop_invoked_with_result({
            let calls = third_calls.clone();
            move |did_pop, value: Option<&bool>| calls.borrow_mut().push((did_pop, value.copied()))
        });
    let mut host = Host::mount([first, second, third]);
    let removed = Rc::new(RefCell::new(Vec::new()));
    host.nav.set_on_did_remove_page({
        let removed = removed.clone();
        move |page| removed.borrow_mut().push(page.name)
    });
    assert_eq!(host.visible("page3"), 1);
    assert_eq!(host.nav.maybe_pop_with_result(true).err(), Some(true));
    host.draw(1);
    assert_eq!(host.visible("page3"), 1);
    assert_eq!(*third_calls.borrow(), [(false, Some(true))]);
    assert!(removed.borrow().is_empty());

    allow_third.set(true);
    assert_eq!(host.nav.maybe_pop_with_result(false).unwrap().name, "page3");
    host.draw(2);
    assert_eq!(host.visible("page3"), 0);
    assert_eq!(host.visible("page2"), 1);
    assert_eq!(
        *third_calls.borrow(),
        [(false, Some(true)), (true, Some(false))]
    );
    assert_eq!(*removed.borrow(), ["page3"]);

    let denied = "some string".to_owned();
    assert_eq!(
        host.nav.maybe_pop_with_result(denied.clone()).err(),
        Some(denied.clone())
    );
    host.draw(3);
    assert_eq!(host.visible("page2"), 1);
    assert_eq!(*second_calls.borrow(), [(false, Some(denied.clone()))]);

    allow_second.set(true);
    let accepted = "another string".to_owned();
    assert_eq!(
        host.nav
            .maybe_pop_with_result(accepted.clone())
            .unwrap()
            .name,
        "page2"
    );
    host.draw(4);
    assert_eq!(host.visible("page2"), 0);
    assert_eq!(host.visible("page1"), 1);
    assert_eq!(
        *second_calls.borrow(),
        [(false, Some(denied)), (true, Some(accepted))]
    );
    assert_eq!(*removed.borrow(), ["page3", "page2"]);

    assert_eq!(host.nav.maybe_pop_with_result(1).err(), Some(1));
    host.draw(5);
    assert_eq!(host.visible("page1"), 1);
    assert_eq!(*first_calls.borrow(), [(false, Some(1))]);
    assert!(!host.nav.can_pop());
    // The same explicitly vetoing root consumes platform Back; an ordinary
    // unguarded root would bubble. This attempt carries no typed payload.
    assert!(host.runtime.handle_back_button());
    assert_eq!(*first_calls.borrow(), [(false, Some(1)), (false, None)]);
    assert_eq!(*removed.borrow(), ["page3", "page2"]);
}

#[test]
fn changing_a_keyed_pages_pop_policy_does_not_reuse_its_old_callback() {
    let old = Rc::new(std::cell::Cell::new(0));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let root = instant_page("root").key(PageKey::new("root").unwrap());
    let initially = instant_page("detail")
        .key(PageKey::new("detail").unwrap())
        .can_pop(false)
        .on_pop_invoked_with_result({
            let old = old.clone();
            move |_, _: Option<&String>| old.set(old.get() + 1)
        });
    let mut host = Host::mount([root.clone(), initially]);
    let detail = host.id();
    assert!(host.nav.maybe_pop_with_result("first".to_owned()).is_err());
    assert_eq!(old.get(), 1);

    let updated = instant_page("detail")
        .key(PageKey::new("detail").unwrap())
        .on_pop_invoked_with_result({
            let observed = observed.clone();
            move |popped, value: Option<&String>| {
                observed.borrow_mut().push((popped, value.cloned()))
            }
        });
    host.set([root, updated], 1);
    assert_eq!(host.id(), detail);
    assert_eq!(
        host.nav
            .maybe_pop_with_result("second".to_owned())
            .unwrap()
            .id,
        detail
    );
    host.draw(2);
    assert_eq!(host.visible("root"), 1);
    assert_eq!(old.get(), 1);
    assert_eq!(*observed.borrow(), [(true, Some("second".to_owned()))]);
}

#[test]
fn a_mounted_pop_scope_observes_each_typed_attempt_before_its_declarative_page() {
    use incular_widgets::PopScope;

    let trace = Rc::new(RefCell::new(Vec::new()));
    let scope = PopScope::new(Widget::from(Text::new("detail")).with_key("detail"))
        .on_pop_invoked_with_any_result({
            let trace = trace.clone();
            move |did_pop, result| {
                let value = result
                    .and_then(|result| result.downcast_ref::<String>())
                    .cloned();
                trace.borrow_mut().push(("scope", did_pop, value));
            }
        });
    let scope_control = scope.controller();
    let detail = Page::new("detail", scope)
        .key(PageKey::new("detail").unwrap())
        .on_pop_invoked_with_result({
            let trace = trace.clone();
            move |did_pop, value: Option<&String>| {
                trace.borrow_mut().push(("page", did_pop, value.cloned()));
            }
        });
    let root = instant_page("root").key(PageKey::new("root").unwrap());
    let mut host = Host::mount([root.clone(), detail.clone().can_pop(false)]);
    let retained = host.id();
    let record = |did_pop, value: &str| {
        [
            ("scope", did_pop, Some(value.to_owned())),
            ("page", did_pop, Some(value.to_owned())),
        ]
    };

    assert_eq!(
        host.nav.maybe_pop_with_result("page veto".to_owned()).err(),
        Some("page veto".to_owned())
    );
    host.draw(1);
    assert_eq!(host.visible("detail"), 1);
    assert_eq!(host.id(), retained);
    assert_eq!(*trace.borrow(), record(false, "page veto"));
    trace.borrow_mut().clear();

    scope_control.set_can_pop(false);
    host.set([root, detail], 2);
    assert_eq!(
        host.nav
            .maybe_pop_with_result("scope veto".to_owned())
            .err(),
        Some("scope veto".to_owned())
    );
    host.draw(3);
    assert_eq!(host.id(), retained);
    assert_eq!(host.visible("detail"), 1);
    assert_eq!(*trace.borrow(), record(false, "scope veto"));
    trace.borrow_mut().clear();

    scope_control.set_can_pop(true);
    assert_eq!(
        host.nav
            .maybe_pop_with_result("accepted".to_owned())
            .unwrap()
            .id,
        retained
    );
    host.draw(4);
    assert_eq!(host.visible("root"), 1);
    assert!(!host.mounted("detail"));
    assert_eq!(*trace.borrow(), record(true, "accepted"));
}

type HistoryLog = Rc<RefCell<Vec<String>>>;

fn record_history(navigator: &Navigator) -> (HistoryLog, NavigatorObserver) {
    let log = HistoryLog::default();
    let observer = navigator.observe({
        let log = log.clone();
        move |event| {
            let (op, route, previous) = match event {
                NavigationEvent::Pushed { route, previous } => ("push", Some(route), previous),
                NavigationEvent::Popped { route, previous } => ("pop", Some(route), previous),
                NavigationEvent::Removed { route, previous } => ("remove", Some(route), previous),
                NavigationEvent::Replaced { route, previous } => {
                    ("replace", Some(route), Some(previous))
                }
                NavigationEvent::ActiveRouteChanged { previous, current } => {
                    ("top", current, previous)
                }
            };
            fn name(route: &Option<Route>) -> &str {
                route.as_ref().map_or("-", |route| &route.name)
            }
            log.borrow_mut()
                .push(format!("{op} {} {}", name(&route), name(&previous)));
        }
    });
    (log, observer)
}

/// navigator_test.dart:4880
#[test]
fn observer_adds_declarative_routes_before_removing_the_old_routes() {
    let nav = Navigator::new();
    let (log, _observer) = record_history(&nav);
    let mut host = Host::mount_navigator(nav, ["first", "second", "third"].map(page));
    assert_eq!(
        log.take(),
        [
            "push first -",
            "push second first",
            "push third second",
            "top third -"
        ]
    );

    host.set(["fourth", "fifth"].map(page), 100);
    assert!(
        !host.mounted("fourth"),
        "the push is reported before this page can mount"
    );
    assert_eq!(
        log.take(),
        [
            "push fourth third",
            "push fifth fourth",
            "remove third -",
            "remove second -",
            "remove first -",
            "top fifth third",
        ]
    );
    host.settle(101);
    assert!(host.mounted("fourth") && host.visible("fourth") == 0);
    assert_eq!(host.visible("fifth"), 1);
    assert!(
        log.borrow().is_empty(),
        "mounting and settling do not repeat observations"
    );
    host.set(["fourth", "fifth"].map(page), 2_000_000);
    assert!(log.borrow().is_empty(), "a no-op keyed update is silent");
}

#[test]
fn declarative_observers_report_distinct_predecessors_for_two_spliced_groups() {
    let nav = Navigator::new();
    let (log, _observer) = record_history(&nav);
    let mut host = Host::mount_navigator(
        nav,
        ["root", "old low", "keep", "old high", "old top"].map(page),
    );
    log.take();
    host.set(["root", "new low", "keep", "new top"].map(page), 100);
    assert_eq!(
        log.take(),
        [
            "push new low old low",
            "push new top old top",
            "remove old top keep",
            "remove old high keep",
            "remove old low root",
            "top new top old top",
        ]
    );
}

#[test]
fn a_declarative_animated_pop_reports_only_surviving_predecessors() {
    let nav = Navigator::new();
    let (log, _observer) = record_history(&nav);
    let mut host = Host::mount_navigator(nav, ["root", "middle", "top"].map(page));
    log.take();
    host.set([page("root")], 100);
    assert_eq!(
        log.take(),
        ["pop top root", "remove middle root", "top root top"]
    );
}

fn assert_only_page(host: &Host, visible: &str, candidates: &[&str]) {
    for &candidate in candidates {
        assert_eq!(
            host.visible(candidate),
            usize::from(candidate == visible),
            "{candidate}"
        );
    }
    assert_eq!(host.nav.current().unwrap().name, visible);
}

/// navigator_test.dart:239
#[test]
fn a_route_built_from_a_page_can_be_pushed_as_a_pageless_route() {
    let home = page("home");
    let mut host = Host::mount([home]);
    let home_id = host.id();
    let removed = Rc::new(RefCell::new(Vec::<String>::new()));
    host.nav.set_on_did_remove_page({
        let removed = removed.clone();
        move |page| removed.borrow_mut().push(page.name)
    });

    let buffered = host.nav.push_with_result::<()>(Route::from(page("page")));
    host.settle(1);
    assert_only_page(&host, "page", &["home", "page"]);
    assert!(!buffered.is_complete());
    assert_eq!(host.nav.pop().unwrap().name, "page");
    host.settle(1_100_000);
    assert_only_page(&host, "home", &["home", "page"]);
    assert_eq!(host.id(), home_id);
    assert!(buffered.is_complete());
    assert!(
        removed.borrow().is_empty(),
        "a pageless push never removes a Page declaration"
    );
}

/// navigator_test.dart:1037
#[test]
fn popping_a_declarative_page_before_its_push_settles_restores_the_original_element() {
    let first = page("Page 1");
    let mut host = Host::mount([first.clone()]);
    let key = Key::from("Page 1");
    let old_home = host.runtime.tree().element_with_key(&key).unwrap();
    let removed = Rc::new(RefCell::new(Vec::<String>::new()));
    host.nav.set_on_did_remove_page({
        let removed = removed.clone();
        move |page| removed.borrow_mut().push(page.name)
    });
    host.set([first, page("Page 2")], 1);
    host.draw(1);
    host.draw(1);
    let entering = host.nav.current().unwrap().transition.animation().unwrap();
    assert!(entering.is_animating() && !entering.is_completed());
    assert_eq!(host.nav.pop().unwrap().name, "Page 2");
    host.settle(2);
    assert_only_page(&host, "Page 1", &["Page 1", "Page 2"]);
    assert_eq!(host.runtime.tree().element_with_key(&key), Some(old_home));
    assert_eq!(removed.take(), ["Page 2"]);
}

/// navigator_test.dart:1066
#[test]
fn removing_a_lower_page_updates_the_overlay_without_replacing_the_visible_page() {
    let visible = page("page 1");
    let mut host = Host::mount([page("page 0"), visible.clone()]);
    let key = Key::from("page 1");
    let top = host.runtime.tree().element_with_key(&key).unwrap();
    let route_id = host.id();
    assert_only_page(&host, "page 1", &["page 0", "page 1"]);
    assert!(host.mounted("page 0"));

    host.set([visible], 1);
    assert_only_page(&host, "page 1", &["page 0", "page 1"]);
    assert!(!host.mounted("page 0"));
    assert_eq!(host.runtime.tree().element_with_key(&key), Some(top));
    host.settle(2);
    assert_only_page(&host, "page 1", &["page 0", "page 1"]);
    assert_eq!(host.runtime.tree().element_with_key(&key), Some(top));
    assert_eq!(host.id(), route_id);
}

/// navigator_test.dart:3810
#[test]
fn an_initial_declarative_history_reveals_its_mounted_pages_in_reverse_order() {
    let nav = Navigator::new();
    let declaration = Rc::new(RefCell::new(vec![
        "initial".to_owned(),
        "second".to_owned(),
        "third".to_owned(),
    ]));
    nav.set_on_did_remove_page({
        let declaration = declaration.clone();
        move |page| assert_eq!(declaration.borrow_mut().pop(), Some(page.name))
    });
    let titles = ["initial", "second", "third"];
    let mut host = Host::mount_navigator(nav, titles.map(page));
    let element_ids = titles.map(|name| {
        host.runtime
            .tree()
            .element_with_key(&Key::from(name))
            .unwrap()
    });
    assert_only_page(&host, "third", &titles);
    for (step, name) in [(1, "second"), (2, "initial")] {
        assert_eq!(host.nav.pop().unwrap().name, titles[3 - step]);
        host.settle(1_100_000 * step as u64);
        assert_only_page(&host, name, &titles);
        assert_eq!(
            host.runtime.tree().element_with_key(&Key::from(name)),
            Some(element_ids[2 - step])
        );
        assert_eq!(declaration.borrow().len(), 3 - step);
    }
}

/// navigator_test.dart:4315
#[test]
fn pageless_routes_reorder_with_their_owner_and_do_not_remove_page_declarations() {
    let [first, second, third] = ["initial", "second", "third"].map(page);
    let mut host = Host::mount([first.clone(), second.clone()]);
    let names = [
        "initial",
        "second",
        "third",
        "second-pageless1",
        "second-pageless2",
        "third-pageless1",
    ];
    let declaration = Rc::new(RefCell::new(vec![
        "initial".to_owned(),
        "second".to_owned(),
    ]));
    host.nav.set_on_did_remove_page({
        let declaration = declaration.clone();
        move |page| {
            declaration
                .borrow_mut()
                .retain(|current| *current != page.name)
        }
    });
    assert_only_page(&host, "second", &names);
    for name in ["second-pageless1", "second-pageless2"] {
        host.nav.push(Route::from(page(name)));
    }
    host.settle(1);
    assert_only_page(&host, "second-pageless2", &names);
    declaration.borrow_mut().push("third".to_owned());
    host.set([first.clone(), second.clone(), third.clone()], 1_100_000);
    host.settle(1_100_001);
    assert_only_page(&host, "third", &names);
    host.nav.push(Route::from(page("third-pageless1")));
    host.settle(2_200_000);
    assert_only_page(&host, "third-pageless1", &names);

    declaration.borrow_mut().swap(1, 2);
    let kept = host
        .runtime
        .tree()
        .element_with_key(&Key::from("second-pageless2"))
        .unwrap();
    host.set([first, third, second], 3_300_000);
    assert_only_page(&host, "second-pageless2", &names);
    assert_eq!(
        host.runtime
            .tree()
            .element_with_key(&Key::from("second-pageless2")),
        Some(kept)
    );
    assert_eq!(
        host.nav
            .routes()
            .iter()
            .map(|route| route.name.as_str())
            .collect::<Vec<_>>(),
        [
            "initial",
            "third",
            "third-pageless1",
            "second",
            "second-pageless1",
            "second-pageless2"
        ]
    );

    for (i, (next, remaining)) in [
        ("second-pageless1", 3),
        ("second", 3),
        ("third-pageless1", 2),
        ("third", 2),
        ("initial", 1),
    ]
    .into_iter()
    .enumerate()
    {
        let outgoing = host.nav.pop().unwrap().name;
        host.settle(4_400_000 + i as u64 * 1_100_000);
        assert_only_page(&host, next, &names);
        assert!(!host.mounted(&outgoing));
        assert_eq!(declaration.borrow().len(), remaining);
    }
}

/// navigator_test.dart:979
#[test]
fn a_legacy_page_pop_veto_keeps_mounted_pop_scopes_and_page_callbacks_silent() {
    use incular_widgets::PopScope;

    let nav = Navigator::new();
    let vetoes = Rc::new(RefCell::new(Vec::new()));
    let traces = Rc::new(RefCell::new(Vec::new()));
    let scope = PopScope::new(Widget::from(Text::new("Page 2")).with_key("Page 2"))
        .on_pop_invoked_with_any_result({
            let traces = traces.clone();
            move |did_pop, result| {
                traces.borrow_mut().push((
                    "scope",
                    did_pop,
                    result
                        .and_then(|result| result.downcast_ref::<String>())
                        .cloned(),
                ));
            }
        });
    let top = Page::new("Page 2", scope)
        .key(PageKey::new("2").unwrap())
        .on_pop_invoked_with_result({
            let traces = traces.clone();
            move |did_pop, value: Option<&String>| {
                traces.borrow_mut().push(("page", did_pop, value.cloned()))
            }
        });
    let removed = Rc::new(RefCell::new(Vec::<String>::new()));
    nav.set_on_did_remove_page({
        let removed = removed.clone();
        move |page| removed.borrow_mut().push(page.name)
    });
    nav.set_on_pop_page({
        let vetoes = vetoes.clone();
        move |route, result| {
            assert_eq!(route.name, "Page 2");
            vetoes.borrow_mut().push(
                result
                    .and_then(|result| result.downcast_ref::<String>())
                    .cloned(),
            );
            false
        }
    });
    let mut host = Host::mount_navigator(nav, [page("Page 1"), top]);
    let id = host.id();
    let revision = host.nav.revision();
    assert!(host.nav.pop().is_none());
    host.settle(1);
    assert_only_page(&host, "Page 2", &["Page 1", "Page 2"]);
    assert!(traces.borrow().is_empty());
    assert_eq!(vetoes.take(), [None::<String>]);

    assert!(
        host.runtime.handle_pop_route(),
        "the veto consumes physical Back without bubbling"
    );
    assert_eq!(
        host.nav.pop_with_result("retained result".to_owned()).err(),
        Some("retained result".to_owned())
    );
    assert_eq!(vetoes.take(), [None, Some("retained result".to_owned())]);
    assert_eq!(host.nav.revision(), revision);
    assert_eq!(host.id(), id);
    assert!(traces.borrow().is_empty() && removed.borrow().is_empty());

    host.nav.set_on_pop_page(|route, result| {
        assert_eq!(route.name, "Page 2");
        assert_eq!(
            result
                .and_then(|result| result.downcast_ref::<String>())
                .map(String::as_str),
            Some("allow")
        );
        true
    });
    assert_eq!(host.nav.pop_with_result("allow".to_owned()).unwrap().id, id);
    host.settle(1_100_000);
    assert_only_page(&host, "Page 1", &["Page 1", "Page 2"]);
    assert_eq!(removed.take(), ["Page 2"]);
    assert_eq!(
        traces.take(),
        [
            ("scope", true, Some("allow".to_owned())),
            ("page", true, Some("allow".to_owned())),
        ]
    );
}

/// navigator_test.dart:3983
#[test]
fn a_pop_scope_veto_is_not_registered_as_route_local_history() {
    use incular_navigation::ModalRoute;
    use incular_widgets::PopScope;

    let scope = PopScope::new(Widget::from(Text::new("page2")).with_key("page2")).can_pop(false);
    let mut host = Host::mount([page("page1"), Page::new("page2", scope)]);
    let tree = host.runtime.tree();
    let top = tree.element_with_key(&Key::from("page2")).unwrap();
    let modal = tree
        .with_element_context(top, |context| ModalRoute::of(context).unwrap())
        .unwrap();
    assert!(!modal.will_handle_pop_internally());
    assert_eq!(
        modal.pop_disposition(),
        incular_navigation::RoutePopDisposition::DoNotPop
    );

    // The explicit pop invokes the route, not the widget-level maybePop veto.
    assert_eq!(host.nav.pop().unwrap().id, modal.id());
    host.settle(2);
    assert_only_page(&host, "page1", &["page1", "page2"]);
}

#[test]
fn a_legacy_decision_cannot_pop_an_unrelated_route_pushed_by_its_callback() {
    use incular_widgets::PopScope;

    let records = Rc::new(RefCell::new(Vec::new()));
    let scope = PopScope::new(Widget::from(Text::new("candidate")).with_key("candidate"))
        .on_pop_invoked({
            let records = records.clone();
            move |popped| records.borrow_mut().push(popped)
        });
    let nav = Navigator::new();
    let host = Host::mount_navigator(nav.clone(), [page("home"), Page::new("candidate", scope)]);
    let id = host.id();
    nav.set_on_pop_page({
        let nav = nav.clone();
        move |candidate, _| {
            assert_eq!(candidate.id, id);
            nav.push(Route::from(page("followup")));
            true
        }
    });
    assert!(nav.pop().is_none());
    assert_eq!(nav.current().unwrap().name, "followup");
    assert!(records.borrow().is_empty());
    // The unkeyed, pageless route ignores the declarative-only hook.
    assert_eq!(nav.pop().unwrap().name, "followup");
    assert_eq!(nav.current().unwrap().id, id);
    nav.clear_on_pop_page();
    assert_eq!(nav.pop().unwrap().id, id);
    assert_eq!(records.take(), [true]);
}

fn capture_page_configuration_error(
    action: impl FnOnce() -> Result<(), incular_navigation::DeclarativePagesError>,
) -> (incular_navigation::DeclarativePagesError, Vec<String>) {
    use incular_core::FlutterError;
    let reports = Rc::new(RefCell::new(Vec::new()));
    let error = FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || action().unwrap_err(),
    );
    (error, reports.take())
}

/// navigator_test.dart:3881
#[test]
fn explicit_declarative_pages_require_exactly_one_removal_callback() {
    use incular_navigation::DeclarativePagesError;

    let mut host = Host::mount([]);
    let revision = host.nav.revision();
    let (error, reports) = capture_page_configuration_error(|| {
        host.nav
            .set_declarative_pages(["initial", "second", "third"].map(page))
    });
    assert_eq!(error, DeclarativePagesError::RemovalCallback);
    if cfg!(debug_assertions) {
        assert_eq!(reports, [error.to_string()]);
        assert_eq!(
            error.to_flutter_error().to_string_deep(),
            "FlutterError\n   Either onDidRemovePage or onPopPage must be provided to use the\n   Navigator.pages API but not both.\n"
        );
    }
    assert_eq!(host.nav.revision(), revision);
    assert!(host.nav.routes().is_empty());

    host.nav.set_on_did_remove_page(|_| {});
    host.nav.set_on_pop_page(|_, _| true);
    let (error, _) =
        capture_page_configuration_error(|| host.nav.set_declarative_pages([page("invalid")]));
    assert_eq!(error, DeclarativePagesError::RemovalCallback);
    assert_eq!(host.nav.revision(), revision);
    host.nav.clear_on_pop_page();
    host.nav.set_declarative_pages([page("initial")]).unwrap();
    host.settle(1);
    assert_only_page(&host, "initial", &["initial", "invalid"]);
}

/// navigator_test.dart:3912
#[test]
fn an_explicit_empty_declarative_list_reports_before_callback_validation() {
    use incular_navigation::DeclarativePagesError;

    let mut host = Host::mount([]);
    let empty_revision = host.nav.revision();
    let (error, reports) = capture_page_configuration_error(|| host.nav.set_declarative_pages([]));
    assert_eq!(error, DeclarativePagesError::Empty);
    assert_eq!(
        error.to_string(),
        "The Navigator.pages must not be empty to use the Navigator.pages API"
    );
    if cfg!(debug_assertions) {
        assert_eq!(reports, [error.to_string()]);
    }
    assert_eq!(host.nav.revision(), empty_revision);
    assert!(host.nav.routes().is_empty());

    host.nav.set_on_pop_page(|_, _| true);
    host.nav.set_declarative_pages([page("initial")]).unwrap();
    host.settle(1);
    let retained = host.id();
    let retained_element = host
        .runtime
        .tree()
        .element_with_key(&Key::from("initial"))
        .unwrap();
    let (error, _) = capture_page_configuration_error(|| host.nav.set_declarative_pages([]));
    assert_eq!(error, DeclarativePagesError::Empty);
    host.settle(1_100_000);
    assert_eq!(host.id(), retained);
    assert_eq!(
        host.runtime.tree().element_with_key(&Key::from("initial")),
        Some(retained_element)
    );
}

type Animations = (DoubleAnimation, DoubleAnimation);
type MountedAnimations = Rc<RefCell<HashMap<&'static str, Animations>>>;

fn animated_page(name: &'static str, mounted: &MountedAnimations) -> Page {
    let label = Widget::from(Text::new(name)).with_key(name);
    let transition = PageRouteBuilder::new(name, label.clone())
        .transitions_builder({
            let mounted = mounted.clone();
            move |primary, secondary, child| {
                mounted
                    .borrow_mut()
                    .insert(name, (primary.clone(), secondary.clone()));
                child
            }
        })
        .build()
        .transition;
    Page::new(name, label)
        .key(PageKey::new(name).unwrap())
        .transition(transition)
}

fn assert_primary_sample(animation: &DoubleAnimation, expected: f32) {
    assert!(
        (animation.value() - expected).abs() < 1e-7,
        "{} != {expected}",
        animation.value()
    );
}

fn assert_chain(lower: &Animations, upper: &Animations) {
    assert_eq!(lower.1.value(), upper.0.value());
}

/// navigator_test.dart:4007
#[test]
fn a_declarative_batch_observes_exact_animation_chains_before_and_after_mounting_the_middle_page() {
    use AnimationStatus::{Completed, Dismissed, Forward};

    let animations = MountedAnimations::default();
    let [first, second, third] =
        ["initial", "second", "third"].map(|name| animated_page(name, &animations));
    let mut host = Host::mount([first.clone()]);
    assert_only_page(&host, "initial", &["initial", "second", "third"]);

    host.set([first.clone(), second.clone(), third], 1);
    host.draw(1);
    let read = |name| animations.borrow()[name].clone();
    let initial = read("initial");
    let last = read("third");
    assert!(!animations.borrow().contains_key("second"));
    assert!(!host.mounted("second"));
    assert_eq!(
        (initial.0.status(), last.0.status(), last.1.status()),
        (Completed, Forward, Dismissed)
    );
    assert_chain(&initial, &last);
    host.draw(30_001);
    assert!(!animations.borrow().contains_key("second") && !host.mounted("second"));
    assert_primary_sample(&last.0, 0.1);
    assert_eq!(
        (initial.0.status(), last.1.status()),
        (Completed, Dismissed)
    );
    assert_chain(&initial, &last);

    host.settle(30_002);
    assert_only_page(&host, "third", &["initial", "second", "third"]);
    let middle = read("second");
    assert!(host.mounted("second"));
    assert_chain(&initial, &middle);
    assert_chain(&middle, &last);
    assert_eq!(
        (
            initial.0.status(),
            middle.0.status(),
            last.0.status(),
            last.1.status()
        ),
        (Completed, Completed, Completed, Dismissed)
    );

    host.set([first, second], 1_100_000);
    host.draw(1_100_000);
    host.draw(1_130_000);
    assert_chain(&initial, &middle);
    assert_chain(&middle, &last);
    assert_eq!(
        (initial.0.status(), middle.0.status(), last.1.status()),
        (Completed, Completed, Dismissed)
    );
    assert_primary_sample(&last.0, 0.9);
    host.settle(1_130_001);
    assert_chain(&initial, &middle);
    assert_chain(&middle, &last);
    assert_eq!(
        (
            initial.0.status(),
            middle.0.status(),
            last.0.status(),
            last.1.status()
        ),
        (Completed, Completed, Dismissed, Dismissed)
    );
}

/// navigator_test.dart:4141
#[test]
fn keyed_page_reversal_rechains_live_animations_before_two_exact_pop_samples() {
    use AnimationStatus::{Completed, Dismissed};

    let animations = MountedAnimations::default();
    let [first, second, third] =
        ["initial", "second", "third"].map(|name| animated_page(name, &animations));
    let mut host = Host::mount([first.clone(), second.clone(), third.clone()]);
    assert_only_page(&host, "third", &["initial", "second", "third"]);
    let read = |name| animations.borrow()[name].clone();
    let [a, b, c] = ["initial", "second", "third"].map(read);
    assert_chain(&a, &b);
    assert_chain(&b, &c);
    assert_eq!(
        (a.0.status(), b.0.status(), c.0.status(), c.1.status()),
        (Completed, Completed, Completed, Dismissed)
    );

    host.set([third, second, first], 1);
    assert_only_page(&host, "initial", &["initial", "second", "third"]);
    assert_chain(&c, &b);
    assert_chain(&b, &a);
    assert_eq!(
        (a.0.status(), b.0.status(), c.0.status(), a.1.status()),
        (Completed, Completed, Completed, Dismissed)
    );

    assert_eq!(host.nav.pop().unwrap().name, "initial");
    host.draw(2);
    host.draw(2);
    host.draw(30_002);
    assert_chain(&c, &b);
    assert_chain(&b, &a);
    assert_primary_sample(&a.0, 0.9);
    assert_eq!(
        (b.0.status(), c.0.status(), a.1.status()),
        (Completed, Completed, Dismissed)
    );
    host.settle(30_003);
    assert_chain(&c, &b);
    assert_chain(&b, &a);
    assert_eq!(
        (a.0.status(), a.1.status(), b.0.status(), c.0.status()),
        (Dismissed, Dismissed, Completed, Completed)
    );

    assert_eq!(host.nav.pop().unwrap().name, "second");
    host.draw(1_100_000);
    host.draw(1_100_000);
    host.draw(1_130_000);
    assert_chain(&c, &b);
    assert_chain(&b, &a);
    assert_primary_sample(&b.0, 0.9);
    assert_eq!(
        (a.0.status(), a.1.status(), c.0.status()),
        (Dismissed, Dismissed, Completed)
    );
    host.settle(1_130_001);
    assert_chain(&c, &b);
    assert_chain(&b, &a);
    assert_eq!(
        (a.0.status(), a.1.status(), b.0.status(), c.0.status()),
        (Dismissed, Dismissed, Dismissed, Completed)
    );
}

fn complete_complex_pageless_sequence(always_complete: bool) {
    let nav = Navigator::new();
    if always_complete {
        nav.set_transition_delegate(|history: &mut incular_navigation::PageTransition| {
            for entry in history.history_mut() {
                entry.mark_for_add();
            }
            for exit in history.exiting_mut() {
                exit.mark_for_complete();
            }
        });
    }
    let [initial, second, third, final_page] = ["initial", "second", "third", "forth"].map(page);
    let mut host = Host::mount_navigator(nav, [initial.clone()]);
    let a = host
        .nav
        .push_with_result::<()>(Route::from(page("initial-pageless1")));
    host.settle(1);
    host.set([initial.clone(), second.clone()], 1_100_000);
    host.settle(1_100_001);
    let b = host
        .nav
        .push_with_result::<()>(Route::from(page("second-pageless1")));
    host.settle(2_200_000);
    let c = host
        .nav
        .push_with_result::<()>(Route::from(page("second-pageless2")));
    host.settle(3_300_000);
    host.set([initial, second.clone(), third.clone()], 4_400_000);
    host.settle(4_400_001);
    let d = host
        .nav
        .push_with_result::<()>(Route::from(page("third-pageless1")));
    host.settle(5_500_000);
    let waiters = [&a, &b, &c, &d];
    let completed = || waiters.map(|waiter| waiter.is_complete());
    assert_eq!(completed(), [false; 4]);

    host.set([third.clone(), second], 6_600_000);
    assert_eq!(completed(), [true, false, false, false]);
    host.set([third], 6_600_001);
    host.settle(6_600_002);
    assert_eq!(completed(), [true, true, true, false]);
    host.set([final_page], 7_700_000);
    assert_eq!(completed(), [true; 4]);
    if always_complete {
        host.draw(7_700_000);
        assert_only_page(&host, "forth", &["initial", "second", "third", "forth"]);
    } else {
        host.settle(7_700_001);
        assert_only_page(&host, "forth", &["initial", "second", "third", "forth"]);
    }
}

/// navigator_test.dart:4442
#[test]
fn removing_each_page_completes_only_its_pageless_route_results() {
    complete_complex_pageless_sequence(false);
}

/// navigator_test.dart:4607
#[test]
fn an_always_complete_delegate_retires_the_same_pageless_results_without_a_transition() {
    complete_complex_pageless_sequence(true);
}

/// navigator_test.dart:4555
#[test]
fn removing_a_different_page_leaves_the_second_pages_pageless_route_undisturbed() {
    let second = page("second");
    let mut host = Host::mount([page("initial"), second.clone()]);
    let removed = Rc::new(RefCell::new(0));
    host.nav.set_on_did_remove_page({
        let removed = removed.clone();
        move |_| *removed.borrow_mut() += 1
    });
    assert_only_page(&host, "second", &["initial", "second", "second-pageless1"]);
    let pending = host
        .nav
        .push_with_result::<()>(Route::from(page("second-pageless1")));
    host.settle(1);
    assert_only_page(
        &host,
        "second-pageless1",
        &["initial", "second", "second-pageless1"],
    );
    let key = Key::from("second-pageless1");
    let element = host.runtime.tree().element_with_key(&key).unwrap();
    host.set([second], 1_100_000);
    host.settle(1_100_001);
    assert_only_page(
        &host,
        "second-pageless1",
        &["initial", "second", "second-pageless1"],
    );
    assert_eq!(host.runtime.tree().element_with_key(&key), Some(element));
    assert!(!pending.is_complete());
    host.nav.pop().unwrap();
    host.settle(2_200_000);
    assert_only_page(&host, "second", &["initial", "second", "second-pageless1"]);
    assert!(pending.is_complete());
    assert_eq!(*removed.borrow(), 0);
    assert_eq!(host.nav.routes().len(), 1);
}

/// navigator_test.dart:943
#[cfg(debug_assertions)]
#[test]
fn route_memory_reports_creation_and_disposal_at_the_retained_lifecycle_boundaries() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};

    let mut host = Host::mount([page("home")]);
    let events = Rc::new(RefCell::new(Vec::new()));
    let _listen = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.library == "widgets" && event.class_name == "Route<T>" {
                events.borrow_mut().push(event);
            }
        }
    });
    let result = host
        .nav
        .push_with_result::<()>(Route::from(page("observed route")));
    assert_eq!(events.borrow().len(), 1);
    let created = events.borrow()[0];
    assert_eq!(created.kind, ObjectEventKind::Created);
    host.settle(1);

    let retained_snapshot = host.nav.pop().unwrap();
    assert!(
        result.is_complete(),
        "logical result completes before visual disposal"
    );
    host.draw(1_100_000);
    host.draw(1_100_000);
    host.draw(1_250_000);
    assert!(host.mounted("observed route"));
    assert_eq!(*events.borrow(), [created]);

    host.settle(1_250_001);
    let seen = events.take();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].id, created.id);
    assert_eq!(seen[1].kind, ObjectEventKind::Disposed);
    assert!(!host.mounted("observed route"));
    assert_eq!(
        retained_snapshot.name, "observed route",
        "the caller can retain a snapshot"
    );
    drop(retained_snapshot);
    assert!(
        events.borrow().is_empty(),
        "dropping a snapshot must not report a second disposal"
    );
}

#[cfg(debug_assertions)]
#[test]
fn a_headless_route_reports_disposal_without_waiting_for_a_presenter_or_snapshot() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};

    let nav = Navigator::new();
    let events = Rc::new(RefCell::new(Vec::new()));
    let _listen = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.class_name == "Route<T>" {
                events.borrow_mut().push(event);
            }
        }
    });
    nav.push(Route::from(page("headless")));
    let popped = nav.pop().unwrap();
    assert_eq!(popped.name, "headless");
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].id, events[1].id);
    assert_eq!(events[0].kind, ObjectEventKind::Created);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
}

/// navigator_test.dart:1011, without taking a dependency on Material's TabBarView.
#[test]
fn declarative_navigators_dispose_cleanly_during_a_nonadjacent_page_warp() {
    use incular_widgets::{Curve, PageController, PageView};

    let controller = PageController::new();
    let empty = Directionality::new(TextDirection::Ltr, Stack::new(Vec::<Widget>::new()));
    let mut runtime = Runtime::new(empty.into()).unwrap();
    let outlets = ["route 0", "route 1", "route 2"].map(|route| {
        let nav = Navigator::new();
        nav.set_pages([page(route)]).unwrap();
        (
            nav.clone(),
            Rc::new(RefCell::new(RouteOutlet::new(
                &nav,
                &runtime.spawner().scope(),
            ))),
        )
    });
    let view = |slots: [usize; 3]| {
        let children = slots.map(|index| {
            outlets[index]
                .1
                .borrow()
                .widget()
                .with_key(Key::Value(500 + index as u64))
        });
        Directionality::new(
            TextDirection::Ltr,
            PageView::new(children).controller(controller.clone()),
        )
        .into()
    };
    let root = runtime.tree().root().unwrap();
    let start = Instant::now();
    let draw = |runtime: &mut Runtime, replacement: Option<Widget>, millis: u64| {
        if let Some(widget) = replacement {
            runtime.schedule_update(root, widget).unwrap();
        }
        runtime
            .run_frame_at(
                Constraints::tight(VIEW),
                start + Duration::from_millis(millis),
            )
            .unwrap();
        runtime.tree().verify_invariants().unwrap();
    };
    let present = |runtime: &Runtime, name: &str| {
        runtime
            .tree()
            .element_with_key(&Key::from(name))
            .is_some()
    };

    draw(&mut runtime, Some(view([0, 1, 2])), 0);
    assert!(present(&runtime, "route 0"));
    assert!(controller.jump_to_page(1));
    assert!(controller.animate_to_page(2, Duration::from_millis(300), Curve::Ease));
    draw(&mut runtime, Some(view([1, 0, 2])), 1);
    for millis in [17, 100, 160, 301, 317] {
        draw(&mut runtime, None, millis);
    }
    draw(&mut runtime, Some(view([0, 1, 2])), 333);
    assert_eq!(controller.page(), Some(2.));
    assert!(present(&runtime, "route 2"));
    assert!(!present(&runtime, "route 0"));
    assert!(!present(&runtime, "route 1"));
}
