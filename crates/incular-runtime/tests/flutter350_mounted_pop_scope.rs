use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_navigation::{Navigator, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{PopScope, SizedBox, Stack, Widget};

const VIEW: Size = Size {
    width: 320.,
    height: 240.,
};

type Scene = (
    Runtime,
    Rc<RefCell<RouteOutlet>>,
    Option<Rc<RefCell<RouteOutlet>>>,
);

fn scene(navigator: &Navigator, inner: Option<&Navigator>) -> Scene {
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let scope = runtime.spawner().scope();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(navigator, &scope)));
    let nested = inner.map(|navigator| Rc::new(RefCell::new(RouteOutlet::new(navigator, &scope))));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();
    (runtime, outlet, nested)
}

fn begin(
    runtime: &mut Runtime,
    outlet: &Rc<RefCell<RouteOutlet>>,
    nested: Option<&Rc<RefCell<RouteOutlet>>>,
) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    RouteOutlet::attach(outlet, runtime).unwrap();
    if let Some(nested) = nested {
        RouteOutlet::attach_nested(outlet, nested).unwrap();
    }
    draw(runtime, outlet);
}

fn draw(runtime: &mut Runtime, outlet: &Rc<RefCell<RouteOutlet>>) {
    RouteOutlet::present_frame(outlet, runtime, Constraints::tight(VIEW)).unwrap();
}

#[test]
fn a_root_pop_scope_veto_claims_system_back_without_popping_the_route() {
    let outer = Navigator::new();
    let nested = Navigator::new();
    nested.push(Route::new(
        "/inner",
        Widget::from(SizedBox::expand()).with_key("inner page"),
    ));
    let (mut runtime, outlet, inner_outlet) = scene(&outer, Some(&nested));
    let calls = Rc::new(RefCell::new(Vec::new()));
    let scope = PopScope::new(RouteOutlet::nested_widget(inner_outlet.as_ref().unwrap()))
        .can_pop(false)
        .on_pop_invoked({
            let calls = calls.clone();
            move |popped| calls.borrow_mut().push(popped)
        });
    let controller = scope.controller();
    let home = outer.push(Route::new("/", scope));
    begin(&mut runtime, &outlet, inner_outlet.as_ref());
    assert!(
        runtime
            .tree()
            .element_with_key(&"inner page".into())
            .is_some()
    );

    assert!(runtime.framework_handles_back());
    assert!(
        runtime.handle_back_button(),
        "a vetoed root still consumes native Back"
    );
    assert_eq!(outer.current().unwrap().id, home);
    assert_eq!(nested.current().unwrap().name, "/inner");
    assert_eq!(*calls.borrow(), [false]);

    controller.set_can_pop(true);
    draw(&mut runtime, &outlet);
    assert!(!runtime.framework_handles_back());
    assert!(
        !runtime.handle_back_button(),
        "neither mounted stack can pop"
    );
    assert_eq!(outer.current().unwrap().id, home);
}

#[test]
fn a_mounted_route_pop_scope_reports_denial_and_then_a_successful_pop() {
    let navigator = Navigator::new();
    let initial = navigator.push(Route::new("/", SizedBox::expand()));
    let (mut runtime, outlet, _) = scene(&navigator, None);
    begin(&mut runtime, &outlet, None);

    let calls = Rc::new(RefCell::new(Vec::new()));
    let scope = PopScope::new(SizedBox::expand())
        .can_pop(false)
        .on_pop_invoked({
            let calls = calls.clone();
            move |popped| calls.borrow_mut().push(popped)
        });
    let controller = scope.controller();
    let detail = navigator.push(Route::new("/detail", scope));
    draw(&mut runtime, &outlet);
    assert!(runtime.handle_back_button());
    assert_eq!(navigator.current().unwrap().id, detail);
    assert_eq!(*calls.borrow(), [false]);

    controller.set_can_pop(true);
    assert!(runtime.handle_back_button());
    assert_eq!(navigator.current().unwrap().id, initial);
    assert_eq!(*calls.borrow(), [false, true]);
    draw(&mut runtime, &outlet);
}

#[test]
fn the_named_app_uses_only_the_current_named_routes_pop_scope() {
    use incular_widgets::WidgetsApp;

    let calls = Rc::new(RefCell::new(Vec::new()));
    let root = PopScope::new(SizedBox::expand())
        .can_pop(false)
        .on_pop_invoked({
            let calls = calls.clone();
            move |did_pop| calls.borrow_mut().push(did_pop)
        });
    let veto = root.controller();
    let app = WidgetsApp::new(root).route("/detail", || SizedBox::expand().into());
    let controller = app.controller();
    let mut runtime = Runtime::new(app.into()).unwrap();
    let constraints = Constraints::tight(VIEW);
    runtime.run_frame(constraints).unwrap();
    controller.push_route("/detail").unwrap();
    runtime.run_frame(constraints).unwrap();

    assert!(runtime.handle_back_button());
    assert_eq!(controller.current_route().location(), "/");
    assert!(
        calls.borrow().is_empty(),
        "the covered root cannot veto the detail"
    );
    runtime.run_frame(constraints).unwrap();

    assert!(runtime.handle_back_button());
    assert_eq!(*calls.borrow(), [false], "the revealed root claims Back");
    veto.set_can_pop(true);
    assert!(!runtime.handle_back_button());
    assert_eq!(controller.current_route().location(), "/");
}

#[test]
fn a_mounted_pop_veto_prevents_a_visual_swipe_until_it_is_removed() {
    use incular_core::{Offset, time::Instant};
    use incular_navigation::PageRouteBuilder;
    use incular_widgets::{BackGestureEvent, PredictiveBackEvent, SwipeEdge};
    use std::time::Duration;

    let nav = Navigator::new();
    let home = nav.push(Route::new("/", SizedBox::expand()));
    let (mut runtime, outlet, _) = scene(&nav, None);
    begin(&mut runtime, &outlet, None);

    let scope = PopScope::new(SizedBox::expand()).can_pop(false);
    let veto = scope.controller();
    let detail = PageRouteBuilder::new("/detail", scope).build();
    let animation = detail.transition.animation().unwrap();
    let detail_id = nav.push(detail);
    let constraints = Constraints::tight(VIEW);
    let now = Instant::now();
    for elapsed in [0, 350] {
        RouteOutlet::present_frame_at(
            &outlet,
            &mut runtime,
            constraints,
            now + Duration::from_millis(elapsed),
        )
        .unwrap();
    }
    assert!(animation.is_completed());
    let start = BackGestureEvent::Start(PredictiveBackEvent::new(
        Some(Offset::new(12., 100.)),
        0.20,
        SwipeEdge::Left,
    ));
    assert!(!runtime.handle_back_gesture(start));
    assert!(animation.is_completed());
    assert!(!nav.user_gesture_in_progress());
    assert!(
        runtime.handle_back_button(),
        "ordinary Back is handled by the veto"
    );
    assert_eq!(nav.current().unwrap().id, detail_id);

    veto.set_can_pop(true);
    assert!(runtime.handle_back_gesture(start));
    assert!((animation.value() - 0.80).abs() < 1e-5);
    assert!(runtime.handle_back_gesture(BackGestureEvent::Commit));
    assert_eq!(nav.current().unwrap().id, home);
}

fn modal_disposition(runtime: &Runtime, key: &str) -> incular_navigation::RoutePopDisposition {
    let tree = runtime.tree();
    let id = tree.element_with_key(&key.into()).unwrap();
    tree.with_element_context(id, |context| {
        incular_navigation::ModalRoute::of(context)
            .expect("mounted neutral page")
            .pop_disposition()
    })
    .unwrap()
}

/// pop_scope_test.dart:40 (route disposition and Android host ownership).
#[test]
fn toggling_a_mounted_root_scope_switches_between_do_not_pop_and_bubble() {
    use incular_navigation::RoutePopDisposition::{Bubble, DoNotPop, Pop};

    let nav = Navigator::new();
    let scope =
        PopScope::new(Widget::from(SizedBox::expand()).with_key("root probe")).can_pop(false);
    let veto = scope.controller();
    let home = nav.push(Route::new("/", scope));
    let (mut runtime, outlet, _) = scene(&nav, None);
    begin(&mut runtime, &outlet, None);
    assert_eq!(modal_disposition(&runtime, "root probe"), DoNotPop);
    assert!(runtime.framework_handles_back());

    veto.set_can_pop(true);
    draw(&mut runtime, &outlet);
    assert_eq!(modal_disposition(&runtime, "root probe"), Bubble);
    assert!(!runtime.framework_handles_back());
    assert_eq!(nav.current().unwrap().id, home);

    nav.push(Route::new(
        "/eligible",
        Widget::from(SizedBox::expand()).with_key("eligible"),
    ));
    draw(&mut runtime, &outlet);
    assert_eq!(modal_disposition(&runtime, "eligible"), Pop);
    assert_eq!(modal_disposition(&runtime, "root probe"), Bubble);
}

/// pop_scope_test.dart:321 (route disposition and Android host ownership).
#[test]
fn removing_the_veto_widget_restores_the_same_roots_bubbling_disposition() {
    use incular_navigation::RoutePopDisposition::{Bubble, DoNotPop};
    use std::cell::Cell;

    let nav = Navigator::new();
    let revision = Rc::new(Cell::new(0));
    let home = nav.push(Route::new(
        "/",
        Widget::stateful_builder(revision.clone(), {
            let revision = revision.clone();
            move |_| {
                let probe = Widget::from(SizedBox::expand()).with_key("root probe");
                if revision.get() == 0 {
                    PopScope::new(probe).can_pop(false).into()
                } else {
                    probe
                }
            }
        }),
    ));
    let (mut runtime, outlet, _) = scene(&nav, None);
    begin(&mut runtime, &outlet, None);
    assert_eq!(modal_disposition(&runtime, "root probe"), DoNotPop);
    assert!(runtime.framework_handles_back());

    revision.set(1);
    draw(&mut runtime, &outlet);
    assert_eq!(modal_disposition(&runtime, "root probe"), Bubble);
    assert!(!runtime.framework_handles_back());
    assert_eq!(nav.current().unwrap().id, home);
    assert!(!runtime.handle_back_button());
}

#[test]
fn a_typed_parent_maybe_pop_delivers_its_result_to_the_mounted_nested_handler_once() {
    use incular_core::{InputEvent, Offset, PointerPhase};
    use incular_widgets::{GestureDetector, HitTestBehavior, NavigatorPopHandler, Text};

    let outer = Navigator::new();
    let inner = Navigator::new();
    let (mut runtime, outlet, inner_outlet) = scene(&outer, Some(&inner));
    let inner_outlet = inner_outlet.unwrap();
    let results = Rc::new(RefCell::new(Vec::new()));
    let button = |label, callback: Rc<dyn Fn()>| {
        GestureDetector::new(
            SizedBox::expand()
                .child(Text::new(label).text_direction(incular_config::TextDirection::Ltr)),
        )
        .behavior(HitTestBehavior::Opaque)
        .on_tap(move || callback())
    };
    let inner_home = button("Nested - home", {
        let inner = inner.clone();
        Rc::new(move || {
            inner.push(Route::new(
                "/nested/one",
                Text::new("Nested - page one").text_direction(incular_config::TextDirection::Ltr),
            ));
        })
    });
    inner.push(Route::new("/nested", inner_home));
    let nested = Widget::from(
        NavigatorPopHandler::new(RouteOutlet::nested_widget(&inner_outlet)).on_pop_with_result({
            let (inner, results) = (inner.clone(), results.clone());
            move |result| {
                assert_eq!(inner.pop().unwrap().name, "/nested/one");
                results.borrow_mut().push(result);
            }
        }),
    );
    let home = button("Home page", {
        let outer = outer.clone();
        Rc::new(move || {
            let _pending = outer.push_with_result::<String>(Route::new("/nested", nested.clone()));
        })
    });
    outer.push(Route::new("/", home));
    begin(&mut runtime, &outlet, Some(&inner_outlet));
    let visible = |runtime: &Runtime, name| {
        runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(name))
    };
    let tap = |runtime: &mut Runtime| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(160., 120.),
            });
        }
    };
    assert!(visible(&runtime, "Home page"));
    tap(&mut runtime);
    draw(&mut runtime, &outlet);
    assert!(visible(&runtime, "Nested - home"));
    tap(&mut runtime);
    draw(&mut runtime, &outlet);
    assert!(visible(&runtime, "Nested - page one"));
    assert!(results.borrow().is_empty());

    let result = "i am a result".to_owned();
    assert_eq!(
        outer.maybe_pop_with_result(result.clone()).err(),
        Some(result.clone())
    );
    assert_eq!(outer.current().unwrap().name, "/nested");
    assert_eq!(*results.borrow(), [Some(serde_json::Value::String(result))]);
    assert_eq!(inner.current().unwrap().name, "/nested");
    draw(&mut runtime, &outlet);
    draw(&mut runtime, &outlet);
    assert!(
        visible(&runtime, "Nested - home"),
        "{}",
        runtime.tree().semantics_debug_dump()
    );
    assert!(!visible(&runtime, "Nested - page one"));
    assert_eq!(results.borrow().len(), 1);

    // Once the nested navigator is at its root, the next parent pop is
    // allowed and does not report another nested result.
    assert_eq!(
        outer
            .maybe_pop_with_result("outer".to_owned())
            .ok()
            .unwrap()
            .name,
        "/nested"
    );
    draw(&mut runtime, &outlet);
    assert!(visible(&runtime, "Home page"));
    assert_eq!(results.borrow().len(), 1);
}
/// pop_scope_test.dart:158, mounted page disposition and host Back ownership.
#[test]
fn a_live_secondary_scope_toggles_programmatic_and_system_back() {
    use std::cell::Cell;

    use incular_config::TextDirection;
    use incular_core::{InputEvent, Offset, PointerPhase};
    use incular_navigation::{PopResult, RoutePopDisposition};
    use incular_widgets::{GestureDetector, HitTestBehavior, Text};

    let nav = Navigator::new();
    let revision = Rc::new(Cell::new(0));
    let callbacks = Rc::new(RefCell::new(Vec::new()));
    let page_text = |label, key| {
        Widget::from(Text::new(label).text_direction(TextDirection::Ltr)).with_key(key)
    };
    let home =
        GestureDetector::new(SizedBox::expand().child(page_text("Home Page", "home route probe")))
            .behavior(HitTestBehavior::Opaque)
            .on_tap({
                let nav = nav.clone();
                let revision = revision.clone();
                let callbacks = callbacks.clone();
                move || {
                    nav.push(Route::new(
                        "/one",
                        Widget::stateful_builder(revision.clone(), {
                            let revision = revision.clone();
                            let callbacks = callbacks.clone();
                            move |_| {
                                PopScope::new(
                                    SizedBox::expand()
                                        .child(page_text("PopScope Page", "detail route probe")),
                                )
                                .can_pop(revision.get() != 1)
                                .on_pop_invoked({
                                    let callbacks = callbacks.clone();
                                    move |success| callbacks.borrow_mut().push(success)
                                })
                                .into()
                            }
                        }),
                    ));
                }
            });
    nav.push(Route::new("/", home));
    let (mut runtime, outlet, _) = scene(&nav, None);
    begin(&mut runtime, &outlet, None);

    let expect_page = |runtime: &Runtime, detail: bool, blocked: bool| {
        let expected = if detail { "PopScope Page" } else { "Home Page" };
        let onstage: Vec<_> = runtime
            .tree()
            .semantics()
            .iter()
            .filter_map(|(_, node)| node.label.as_deref())
            .filter(|label| matches!(*label, "Home Page" | "PopScope Page"))
            .collect();
        assert_eq!(onstage, [expected]);
        assert_eq!(runtime.framework_handles_back(), detail);
        assert_eq!(
            modal_disposition(
                runtime,
                if detail {
                    "detail route probe"
                } else {
                    "home route probe"
                }
            ),
            match (detail, blocked) {
                (true, true) => RoutePopDisposition::DoNotPop,
                (true, false) => RoutePopDisposition::Pop,
                (false, _) => RoutePopDisposition::Bubble,
            }
        );
    };
    let next = |runtime: &mut Runtime| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(160., 120.),
            });
        }
        draw(runtime, &outlet);
        assert_eq!(nav.current().unwrap().name, "/one");
        expect_page(runtime, true, false);
    };
    expect_page(&runtime, false, false);

    next(&mut runtime);
    assert!(matches!(nav.maybe_pop(), PopResult::Popped(_)));
    draw(&mut runtime, &outlet);
    expect_page(&runtime, false, false);

    next(&mut runtime);
    assert!(runtime.handle_pop_route());
    draw(&mut runtime, &outlet);
    expect_page(&runtime, false, false);

    next(&mut runtime);
    let detail = nav.current().unwrap().id;
    let detail_key = "detail route probe".into();
    let before = runtime.tree().element_with_key(&detail_key).unwrap();
    revision.set(1);
    draw(&mut runtime, &outlet);
    expect_page(&runtime, true, true);
    assert!(matches!(nav.maybe_pop(), PopResult::Blocked));
    draw(&mut runtime, &outlet);
    expect_page(&runtime, true, true);
    assert!(runtime.handle_pop_route());
    draw(&mut runtime, &outlet);
    expect_page(&runtime, true, true);
    assert_eq!(nav.current().unwrap().id, detail);
    assert_eq!(runtime.tree().element_with_key(&detail_key), Some(before));

    revision.set(2);
    draw(&mut runtime, &outlet);
    expect_page(&runtime, true, false);
    assert_eq!(runtime.tree().element_with_key(&detail_key), Some(before));
    assert!(matches!(nav.maybe_pop(), PopResult::Popped(_)));
    draw(&mut runtime, &outlet);
    expect_page(&runtime, false, false);

    next(&mut runtime);
    assert!(runtime.handle_pop_route());
    draw(&mut runtime, &outlet);
    expect_page(&runtime, false, false);
    assert_eq!(*callbacks.borrow(), [true, true, false, false, true, true]);
}

/// pop_scope_test.dart:366 (two mounts of the same descriptor).
#[test]
fn duplicate_root_guards_keep_owning_android_back_until_both_unmount() {
    use incular_navigation::RoutePopDisposition::{Bubble, DoNotPop};
    use std::cell::Cell;

    let nav = Navigator::new();
    let removed = Rc::new(Cell::new(0));
    let duplicate: Widget = PopScope::new(SizedBox::square(10.)).can_pop(false).into();
    let home = nav.push(Route::new(
        "/",
        Widget::stateful_builder(removed.clone(), {
            let removed = removed.clone();
            move |_| {
                let probe = Widget::from(SizedBox::expand()).with_key("disposition probe");
                let mut children = vec![probe];
                for index in removed.get()..2 {
                    let key = if index == 0 {
                        "first guard mount"
                    } else {
                        "second guard mount"
                    };
                    children.push(Widget::from(Stack::new([duplicate.clone()])).with_key(key));
                }
                Stack::new(children).into()
            }
        }),
    ));
    let (mut runtime, outlet, _) = scene(&nav, None);
    begin(&mut runtime, &outlet, None);
    let key = "disposition probe".into();
    let initial_probe = runtime.tree().element_with_key(&key).unwrap();
    let first = "first guard mount".into();
    let second = "second guard mount".into();
    let first_mount = runtime.tree().element_with_key(&first).unwrap();
    let second_mount = runtime.tree().element_with_key(&second).unwrap();
    for (count, expected_disposition, owns_back) in
        [(0, DoNotPop, true), (1, DoNotPop, true), (2, Bubble, false)]
    {
        removed.set(count);
        draw(&mut runtime, &outlet);
        assert_eq!(
            modal_disposition(&runtime, "disposition probe"),
            expected_disposition
        );
        assert_eq!(runtime.framework_handles_back(), owns_back);
        assert_eq!(runtime.handle_back_button(), owns_back);
        assert_eq!(nav.current().unwrap().id, home);
        assert_eq!(runtime.tree().element_with_key(&key), Some(initial_probe));
        assert_eq!(
            runtime.tree().element_with_key(&first),
            (count == 0).then_some(first_mount)
        );
        assert_eq!(
            runtime.tree().element_with_key(&second),
            (count < 2).then_some(second_mount)
        );
    }
}

#[test]
fn a_hidden_retained_guard_owns_back_until_it_really_unmounts() {
    use incular_core::Color;
    use incular_navigation::RoutePopDisposition::{Bubble, DoNotPop};
    use incular_rendering::PaintCommand;
    use incular_widgets::Visibility;
    use std::cell::Cell;

    let nav = Navigator::new();
    let mode = Rc::new(Cell::new(0));
    let attempts = Rc::new(RefCell::new(Vec::new()));
    let ink = Color::rgba(71, 198, 113, 255);
    let guard: Widget =
        PopScope::new(Widget::box_(Size::new(30., 30.), ink).with_key("hideable guard child"))
            .can_pop(false)
            .on_pop_invoked({
                let attempts = attempts.clone();
                move |did_pop| attempts.borrow_mut().push(did_pop)
            })
            .into();
    let home = nav.push(Route::new(
        "/",
        Widget::stateful_builder(mode.clone(), {
            let mode = mode.clone();
            move |_| {
                Stack::new([
                    Widget::from(SizedBox::expand()).with_key("route probe"),
                    Visibility::new(guard.clone())
                        .visible(mode.get() == 0)
                        .maintain_state(mode.get() != 2)
                        .into(),
                ])
                .into()
            }
        }),
    ));
    let (mut runtime, outlet, _) = scene(&nav, None);
    begin(&mut runtime, &outlet, None);
    let key = "hideable guard child".into();
    let original = runtime.tree().element_with_key(&key).unwrap();

    for state in 0..3 {
        mode.set(state);
        let (frame, _) =
            RouteOutlet::present_frame(&outlet, &mut runtime, Constraints::tight(VIEW)).unwrap();
        let mounted = state != 2;
        assert_eq!(
            runtime.tree().element_with_key(&key),
            mounted.then_some(original)
        );
        assert_eq!(nav.current().unwrap().id, home);
        assert_eq!(
            modal_disposition(&runtime, "route probe"),
            if mounted { DoNotPop } else { Bubble }
        );
        assert_eq!(runtime.framework_handles_back(), mounted);
        assert_eq!(runtime.handle_back_button(), mounted);
        assert_eq!(
            frame.expanded().commands().iter().any(
                |command| matches!(command, PaintCommand::Rect { color, .. } if *color == ink)
            ),
            state == 0,
        );
        runtime.tree().verify_invariants().unwrap();
    }
    assert_eq!(*attempts.borrow(), [false, false]);
}

#[test]
fn disabled_hidden_tab_does_not_intercept_back_or_pop_its_detail() {
    use incular_widgets::{IndexedStack, NavigatorPopHandler};
    use std::cell::Cell;

    let outer = Navigator::new();
    let inner = Navigator::new();
    let inside = inner.push(Route::new(
        "/inner",
        Widget::from(SizedBox::expand()).with_key("inner root"),
    ));
    let tab = Rc::new(Cell::new(0));
    let calls = Rc::new(Cell::new(0));
    let (mut runtime, outlet, inner_outlet) = scene(&outer, Some(&inner));
    let inner_outlet = inner_outlet.unwrap();
    let handler = NavigatorPopHandler::new(RouteOutlet::nested_widget(&inner_outlet)).on_pop({
        let inner = inner.clone();
        let calls = calls.clone();
        move || {
            calls.set(calls.get() + 1);
            inner.pop();
        }
    });
    let enabled = handler.controller();
    let tab_child: Widget = handler.into();
    let home = outer.push(Route::new(
        "/",
        Widget::stateful_builder(tab.clone(), {
            let tab = tab.clone();
            move |_| {
                IndexedStack::new([
                    tab_child.clone(),
                    Widget::from(SizedBox::expand()).with_key("other tab"),
                ])
                .index((tab.get() < 2).then_some(tab.get() as usize))
                .into()
            }
        }),
    ));
    begin(&mut runtime, &outlet, Some(&inner_outlet));
    let detail = inner.push(Route::new(
        "/inner/detail",
        Widget::from(SizedBox::expand()).with_key("inner detail"),
    ));
    draw(&mut runtime, &outlet);
    draw(&mut runtime, &outlet);
    let detail_key = "inner detail".into();
    let detail_mount = runtime.tree().element_with_key(&detail_key).unwrap();
    assert!(runtime.framework_handles_back());

    enabled.set_enabled(false);
    for inactive in [1, 2] {
        tab.set(inactive);
        draw(&mut runtime, &outlet);
        draw(&mut runtime, &outlet);
        assert_eq!(
            runtime.tree().element_with_key(&detail_key),
            Some(detail_mount)
        );
        let host_owns = runtime.framework_handles_back();
        let framework_consumed = runtime.handle_back_button();
        assert_eq!(
            (
                host_owns,
                framework_consumed,
                inner.current().unwrap().id,
                calls.get()
            ),
            (false, false, detail, 0),
        );
    }

    enabled.set_enabled(true);
    tab.set(0);
    draw(&mut runtime, &outlet);
    draw(&mut runtime, &outlet);
    assert_eq!(
        runtime.tree().element_with_key(&detail_key),
        Some(detail_mount)
    );
    assert!(runtime.framework_handles_back());
    assert!(runtime.handle_back_button());
    draw(&mut runtime, &outlet);
    assert_eq!(inner.current().unwrap().id, inside);
    assert_eq!(outer.current().unwrap().id, home);
    assert!(!runtime.framework_handles_back());
    runtime.tree().verify_invariants().unwrap();
}

#[test]
fn switching_tabs_cancels_an_in_flight_predictive_back_without_popping_the_hidden_route() {
    use incular_core::{Offset, time::Instant};
    use incular_navigation::PageRouteBuilder;
    use incular_widgets::{BackGestureEvent, IndexedStack, PredictiveBackEvent, SwipeEdge};
    use std::{cell::Cell, time::Duration};

    let outer = Navigator::new();
    let inner = Navigator::new();
    let inside = inner.push(Route::new("/inner", SizedBox::expand()));
    let tab = Rc::new(Cell::new(0));
    let (mut runtime, outlet, inner_outlet) = scene(&outer, Some(&inner));
    let inner_outlet = inner_outlet.unwrap();
    let nested = RouteOutlet::nested_widget(&inner_outlet);
    let home = outer.push(Route::new(
        "/",
        Widget::stateful_builder(tab.clone(), {
            let tab = tab.clone();
            move |_| {
                IndexedStack::new([nested.clone(), SizedBox::expand().into()])
                    .index(tab.get() as usize)
                    .into()
            }
        }),
    ));
    begin(&mut runtime, &outlet, Some(&inner_outlet));

    let detail = PageRouteBuilder::new("/inner/detail", SizedBox::expand()).build();
    let animation = detail.transition.animation().unwrap();
    let detail = inner.push(detail);
    let time = Instant::now();
    let draw_at = |runtime: &mut Runtime, elapsed| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            Constraints::tight(VIEW),
            time + Duration::from_millis(elapsed),
        )
        .unwrap();
    };
    draw_at(&mut runtime, 0);
    draw_at(&mut runtime, 350);
    assert!(animation.is_completed());
    let sample = |progress| {
        PredictiveBackEvent::new(Some(Offset::new(15., 120.)), progress, SwipeEdge::Left)
    };
    assert!(runtime.handle_back_gesture(BackGestureEvent::Start(sample(0.25))));
    assert!(inner.user_gesture_in_progress());
    assert!((animation.value() - 0.75).abs() < 0.001);

    tab.set(1);
    draw_at(&mut runtime, 400);
    assert!(!runtime.framework_handles_back());
    assert!(!runtime.handle_back_gesture(BackGestureEvent::Update(sample(0.8))));
    assert!(!runtime.handle_back_gesture(BackGestureEvent::Commit));
    assert!(!runtime.handle_back_button());
    assert_eq!(inner.current().unwrap().id, detail);

    draw_at(&mut runtime, 450);
    draw_at(&mut runtime, 850);
    assert!(!inner.user_gesture_in_progress());
    assert!(animation.is_completed());

    tab.set(0);
    draw_at(&mut runtime, 900);
    assert!(runtime.framework_handles_back());
    assert!(runtime.handle_back_gesture(BackGestureEvent::Start(sample(0.35))));
    assert!(runtime.handle_back_gesture(BackGestureEvent::Commit));
    assert_eq!(inner.current().unwrap().id, inside);
    assert_eq!(outer.current().unwrap().id, home);
}
