//! Android host Back ownership as a property of the mounted route tree.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, TextDirection};
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_navigation::{Navigator, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Builder, Directionality, GestureDetector, HitTestBehavior, PopScope, SizedBox, Stack, Text,
    Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

struct Host {
    navigator: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
}

impl Host {
    fn mount(navigator: Navigator) -> Self {
        Self::mount_with(navigator, |_, _, _| {})
    }

    fn mount_with(
        navigator: Navigator,
        configure: impl FnOnce(&Navigator, &Rc<RefCell<RouteOutlet>>, &Runtime),
    ) -> Self {
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &navigator,
            &runtime.spawner().scope(),
        )));
        configure(&navigator, &outlet, &runtime);
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || {
                    Stack::new([Directionality::new(
                        TextDirection::Ltr,
                        outlet.borrow().widget(),
                    )])
                    .into()
                }
            })
            .unwrap();
        runtime.run_frame(Constraints::tight(VIEW)).unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let mut host = Self {
            navigator,
            runtime,
            outlet,
        };
        host.present();
        host
    }

    fn present(&mut self) {
        RouteOutlet::present_frame(&self.outlet, &mut self.runtime, Constraints::tight(VIEW))
            .unwrap();
        self.runtime.tree().verify_invariants().unwrap();
    }

    fn expect(&self, name: &str, handles: bool) {
        assert_eq!(self.navigator.current().unwrap().name, name);
        assert_eq!(self.runtime.framework_handles_back(), handles);
        let onstage_names: Vec<_> = self
            .runtime
            .tree()
            .semantics()
            .iter()
            .filter_map(|(_, node)| node.label.as_deref())
            .filter(|name| ["/", "/one", "/one/one"].contains(name))
            .collect();
        assert_eq!(onstage_names, [name]);
    }

    fn tap(&mut self, x: f32) {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = self.runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(x, 300.),
            });
        }
        self.present();
    }

    fn back(&mut self, system: bool) {
        if system {
            assert!(self.runtime.handle_pop_route());
            self.present();
        } else {
            self.tap(200.);
        }
    }
}

fn page(name: &'static str, next: Option<(&'static str, Option<&'static str>)>) -> Route {
    use incular_widgets::{Column, Expanded, Row};
    let body = Builder::new(move |context| {
        let navigator = Navigator::of(context);
        let control = |action: Box<dyn Fn()>| {
            Expanded::new(
                GestureDetector::new(SizedBox::expand())
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(action),
            )
        };
        let back = {
            let navigator = navigator.clone();
            control(Box::new(move || {
                navigator.pop().unwrap();
            }))
        };
        let forward = control(Box::new(move || {
            let (next, after) = next.unwrap();
            navigator.push(page(next, after.map(|name| (name, None))));
        }));
        Column::new([
            Widget::from(Text::new(name)),
            Widget::from(Expanded::new(Row::new([back, forward]))),
        ])
        .into()
    });
    Route::new(name, body)
}

/// navigator_test.dart:5359
#[test]
fn the_mounted_root_does_not_claim_android_back_by_default() {
    let nav = Navigator::new();
    nav.push(Route::new("/", Text::new("/")));
    let mut host = Host::mount(nav);
    host.expect("/", false);
    assert!(!host.runtime.handle_pop_route());
    host.expect("/", false);
}

fn single_stack_round_trip(system: bool) {
    let nav = Navigator::new();
    nav.push(page("/", Some(("/one", Some("/one/one")))));
    let mut host = Host::mount(nav);
    host.expect("/", false);
    host.tap(600.);
    host.expect("/one", true);
    host.back(system);
    host.expect("/", false);
    host.tap(600.);
    host.expect("/one", true);
    host.tap(600.);
    host.expect("/one/one", true);
    host.back(system);
    host.expect("/one", true);
    host.back(system);
    host.expect("/", false);
}

/// navigator_test.dart:5370
#[test]
fn mounted_push_and_pop_update_android_back_ownership_at_each_depth() {
    single_stack_round_trip(false);
}

/// navigator_test.dart:5447
#[test]
fn system_pop_route_updates_the_same_android_back_ownership() {
    single_stack_round_trip(true);
}

fn guarded_root(starting_allows_pop: bool) {
    let nav = Navigator::new();
    let guard = PopScope::new(Text::new("/")).can_pop(starting_allows_pop);
    let controller = guard.controller();
    nav.push(Route::new("/", guard));
    let mut host = Host::mount(nav);
    for can_pop in [
        starting_allows_pop,
        !starting_allows_pop,
        starting_allows_pop,
    ] {
        controller.set_can_pop(can_pop);
        host.present();
        assert!(
            !host.navigator.can_pop(),
            "the root is still the only route"
        );
        host.expect("/", !can_pop);
        assert_eq!(host.runtime.handle_pop_route(), !can_pop);
    }
}

/// navigator_test.dart:5524
#[test]
fn a_root_pop_scope_that_starts_enabled_updates_android_back_ownership() {
    guarded_root(true);
}

/// navigator_test.dart:5563
#[test]
fn a_root_pop_scope_that_starts_disabled_updates_android_back_ownership() {
    guarded_root(false);
}

type RouteAction = Rc<dyn Fn(&Navigator)>;

fn links<const N: usize>(title: &'static str, actions: [RouteAction; N]) -> Widget {
    use incular_widgets::{Column, Expanded, Row};
    Builder::new(move |context| {
        let navigator = Navigator::of(context);
        let links = actions.each_ref().map(|action| {
            let navigator = navigator.clone();
            let action = action.clone();
            Expanded::new(
                GestureDetector::new(SizedBox::expand())
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(move || action(&navigator)),
            )
        });
        Column::new([
            Widget::from(Text::new(title)),
            Widget::from(Expanded::new(Row::new(links))),
        ])
        .into()
    })
    .into()
}

struct Nested {
    host: Host,
    inner: Navigator,
    guard: Option<incular_widgets::PopScopeController>,
}

impl Nested {
    fn mount(with_guard: bool) -> Self {
        use incular_widgets::NavigatorPopHandler;
        let outer = Navigator::new();
        let inner = Navigator::new();
        let (detail, guard) = if with_guard {
            let pop = PopScope::new(Text::new("Nested PopScope"));
            let controller = pop.controller();
            (Route::new("Nested PopScope", pop), Some(controller))
        } else {
            (
                Route::new("Nested details", Text::new("Nested details")),
                None,
            )
        };
        inner.push(Route::new(
            "Nested home",
            links(
                "Nested home",
                [
                    Rc::new(|_| {}),
                    Rc::new(move |navigator| {
                        navigator.push(detail.clone());
                    }),
                ],
            ),
        ));

        let nested_outlet = Rc::new(RefCell::new(None::<Rc<RefCell<RouteOutlet>>>));
        outer.push(Route::new(
            "/",
            links(
                "/",
                [
                    Rc::new(|nav| {
                        nav.push(Route::new("/one", Text::new("/one")));
                    }),
                    Rc::new({
                        let nested_outlet = nested_outlet.clone();
                        let inner = inner.clone();
                        let guard = guard.clone();
                        move |nav| {
                            let widget = RouteOutlet::nested_widget(
                                nested_outlet.borrow().as_ref().unwrap(),
                            );
                            let child = NavigatorPopHandler::new(widget).on_pop_with_result({
                                let inner = inner.clone();
                                let guard = guard.clone();
                                move |_| {
                                    if guard.as_ref().is_none_or(|guard| guard.can_pop()) {
                                        let _ = inner.pop();
                                    }
                                }
                            });
                            nav.push(Route::new("/nested", child));
                        }
                    }),
                ],
            ),
        ));
        let mut host = Host::mount(outer);
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &inner,
            &host.runtime.spawner().scope(),
        )));
        RouteOutlet::attach_nested(&host.outlet, &outlet).unwrap();
        *nested_outlet.borrow_mut() = Some(outlet);
        host.present();
        Self { host, inner, guard }
    }

    fn expect(&self, label: &str, handles: bool) {
        let visible: Vec<_> = self
            .host
            .runtime
            .tree()
            .semantics()
            .iter()
            .filter_map(|(_, node)| node.label.as_deref())
            .filter(|label| {
                [
                    "/",
                    "/one",
                    "Nested home",
                    "Nested details",
                    "Nested PopScope",
                ]
                .contains(label)
            })
            .collect();
        assert_eq!(visible, [label]);
        assert_eq!(
            self.host.runtime.framework_handles_back(),
            handles,
            "at {label}"
        );
    }

    fn back(&mut self, system: bool) {
        if system {
            assert!(self.host.runtime.handle_pop_route());
        } else if self.host.navigator.current().unwrap().name == "/nested" && self.inner.can_pop() {
            self.inner.pop().unwrap();
        } else {
            self.host.navigator.pop().unwrap();
        }
        self.host.present();
    }
}

/// navigator_test.dart:5604, both runtime expansions
#[test]
fn nested_back_ownership_remains_true_until_the_outer_stack_returns_home() {
    for system in [true, false] {
        let mut scene = Nested::mount(false);
        scene.expect("/", false);
        scene.host.tap(200.);
        scene.expect("/one", true);
        scene.back(system);
        scene.expect("/", false);
        scene.host.tap(600.);
        scene.expect("Nested home", true);
        scene.host.tap(600.);
        scene.expect("Nested details", true);
        scene.back(system);
        scene.expect("Nested home", true);
        scene.back(system);
        scene.expect("/", false);
    }
}

/// navigator_test.dart:5705
#[test]
fn nested_pop_veto_does_not_return_android_back_ownership_to_the_os() {
    let mut scene = Nested::mount(true);
    scene.expect("/", false);
    scene.host.tap(200.);
    scene.expect("/one", true);
    scene.back(true);
    scene.expect("/", false);
    scene.host.tap(600.);
    scene.expect("Nested home", true);
    scene.host.tap(600.);
    scene.expect("Nested PopScope", true);
    scene.back(true);
    scene.expect("Nested home", true);
    scene.host.tap(600.);
    scene.expect("Nested PopScope", true);

    scene.guard.as_ref().unwrap().set_can_pop(false);
    scene.host.present();
    scene.expect("Nested PopScope", true);
    scene.back(true);
    scene.expect("Nested PopScope", true);
    scene.guard.as_ref().unwrap().set_can_pop(true);
    scene.host.present();
    scene.expect("Nested PopScope", true);
    scene.back(true);
    scene.expect("Nested home", true);
    scene.back(true);
    scene.expect("/", false);
}

#[test]
fn unclaimed_predictive_commit_falls_back_to_pop_route_once() {
    use incular_widgets::{BackGestureEvent, PredictiveBackEvent, SwipeEdge};
    let nav = Navigator::new();
    for name in ["/", "/one", "/one/one"] {
        nav.push(Route::new(name, Text::new(name)));
    }
    let mut host = Host::mount(nav);
    let event = PredictiveBackEvent::new(Some(Offset::new(8., 100.)), 0., SwipeEdge::Left);
    assert!(
        !host
            .runtime
            .handle_host_back_gesture(BackGestureEvent::Start(event))
    );
    assert!(
        host.runtime
            .handle_host_back_gesture(BackGestureEvent::Commit)
    );
    host.present();
    host.expect("/one", true);
    assert!(
        host.runtime
            .handle_host_back_gesture(BackGestureEvent::Commit)
    );
    host.present();
    host.expect("/", false);
    assert!(
        !host
            .runtime
            .handle_host_back_gesture(BackGestureEvent::Commit)
    );
}

#[test]
fn a_followed_predictive_commit_never_also_falls_back_to_back() {
    use incular_navigation::PageRouteBuilder;
    use incular_widgets::{BackGestureEvent, PredictiveBackEvent, SwipeEdge};
    use std::time::Duration;

    let nav = Navigator::new();
    for name in ["/", "/one", "/one/one"] {
        nav.push(
            PageRouteBuilder::new(name, Text::new(name))
                .reverse_transition_duration(Duration::ZERO)
                .build(),
        );
    }
    let mut host = Host::mount(nav);
    assert!(
        host.navigator
            .current()
            .unwrap()
            .transition
            .animation()
            .unwrap()
            .is_completed()
    );
    let swipe =
        |progress| PredictiveBackEvent::new(Some(Offset::new(8., 100.)), progress, SwipeEdge::Left);
    assert!(
        host.runtime
            .handle_host_back_gesture(BackGestureEvent::Start(swipe(0.)))
    );
    assert!(
        host.runtime
            .handle_host_back_gesture(BackGestureEvent::Update(swipe(0.5)))
    );
    assert!(
        host.runtime
            .handle_host_back_gesture(BackGestureEvent::Commit)
    );
    assert_eq!(
        host.navigator
            .routes()
            .iter()
            .map(|route| route.name.as_str())
            .collect::<Vec<_>>(),
        ["/", "/one"]
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Declaration {
    Home,
    One,
    Blocked,
    ExplicitlyAllowed,
}

fn apply_declarations(
    navigator: &Navigator,
    declarations: &Rc<RefCell<Vec<Declaration>>>,
    parental_scope: &incular_widgets::PopScopeController,
    allowed_callbacks: Option<&Rc<Cell<usize>>>,
) {
    use incular_navigation::{Page, PageKey};

    let list = declarations.borrow().clone();
    let pages = list.iter().copied().map(|item| {
        let (title, content) = match item {
            Declaration::Home => {
                let add = |next| -> RouteAction {
                    let declarations = declarations.clone();
                    let parental_scope = parental_scope.clone();
                    let allowed_callbacks = allowed_callbacks.cloned();
                    Rc::new(move |navigator| {
                        declarations.borrow_mut().push(next);
                        apply_declarations(
                            navigator,
                            &declarations,
                            &parental_scope,
                            allowed_callbacks.as_ref(),
                        );
                    })
                };
                let home = if allowed_callbacks.is_some() {
                    links(
                        "Home page",
                        [
                            add(Declaration::One),
                            add(Declaration::Blocked),
                            add(Declaration::ExplicitlyAllowed),
                        ],
                    )
                } else {
                    links(
                        "Home page",
                        [add(Declaration::One), add(Declaration::Blocked)],
                    )
                };
                ("Home page", home)
            }
            Declaration::One => ("Page one", Text::new("Page one").into()),
            Declaration::Blocked => (
                "Cannot pop page",
                PopScope::new(Text::new("Cannot pop page"))
                    .can_pop(false)
                    .into(),
            ),
            Declaration::ExplicitlyAllowed => (
                "Can pop page",
                PopScope::new(links(
                    "Can pop page",
                    [
                        Rc::new(|nav: &Navigator| {
                            nav.pop().unwrap();
                        }) as RouteAction,
                        Rc::new(|_| {}),
                    ],
                ))
                .can_pop(true)
                .on_pop_invoked({
                    let called = allowed_callbacks.unwrap().clone();
                    move |did_pop| {
                        assert!(did_pop);
                        called.set(called.get() + 1);
                    }
                })
                .into(),
            ),
        };
        Page::new(title, content).key(PageKey::new(title).unwrap())
    });
    navigator.set_pages(pages).unwrap();
    parental_scope.set_can_pop(list.len() <= 1);
}

struct PageScene {
    host: Host,
    inner: Navigator,
    declarations: Rc<RefCell<Vec<Declaration>>>,
    parent_guard: incular_widgets::PopScopeController,
    allowed_callbacks: Option<Rc<Cell<usize>>>,
}

impl PageScene {
    fn new(initial: Vec<Declaration>, monitor_allowed_pop: bool) -> Self {
        let outer = Navigator::new();
        let inner = Navigator::new();
        let declarations = Rc::new(RefCell::new(initial));
        let allowed_callbacks = monitor_allowed_pop.then(|| Rc::new(Cell::new(0)));
        let mut guard = None;
        let host = Host::mount_with(outer, |outer, outlet, runtime| {
            let nested = Rc::new(RefCell::new(RouteOutlet::new(
                &inner,
                &runtime.spawner().scope(),
            )));
            RouteOutlet::attach_nested(outlet, &nested).unwrap();
            // The nesting declaration is weak, so keep the child outlet
            // alive for the outer route's entire mounted lifetime.
            let widget = Builder::new(move |_| RouteOutlet::nested_widget(&nested));
            let scoped = PopScope::new(widget);
            let parental_scope = scoped.controller();
            inner.set_on_did_remove_page({
                let declarations = declarations.clone();
                let parental_scope = parental_scope.clone();
                move |_| {
                    let mut pages = declarations.borrow_mut();
                    assert!(matches!(
                        pages.pop(),
                        Some(Declaration::One | Declaration::ExplicitlyAllowed)
                    ));
                    parental_scope.set_can_pop(pages.len() <= 1);
                }
            });
            apply_declarations(
                &inner,
                &declarations,
                &parental_scope,
                allowed_callbacks.as_ref(),
            );
            guard = Some(parental_scope);
            outer.push(Route::new("/", scoped));
        });
        Self {
            host,
            inner,
            declarations,
            parent_guard: guard.unwrap(),
            allowed_callbacks,
        }
    }

    fn expect(&self, title: &str, handles: bool) {
        let visible: Vec<_> = self
            .host
            .runtime
            .tree()
            .semantics()
            .iter()
            .filter_map(|(_, node)| node.label.as_deref())
            .filter(|name| {
                ["Home page", "Page one", "Cannot pop page", "Can pop page"].contains(name)
            })
            .collect();
        assert_eq!(visible, [title]);
        assert_eq!(self.inner.current().unwrap().name, title);
        assert_eq!(
            self.host.runtime.framework_handles_back(),
            handles,
            "for {title}"
        );
    }

    fn system_back(&mut self) {
        assert!(self.host.runtime.handle_pop_route());
        self.host.present();
    }
}

/// navigator_test.dart:5833
#[test]
fn declarative_back_ownership_tracks_add_block_and_direct_page_removal() {
    let mut scene = PageScene::new(vec![Declaration::Home], false);
    scene.expect("Home page", false);
    scene.host.tap(200.);
    scene.expect("Page one", true);
    scene.system_back();
    scene.expect("Home page", false);
    scene.host.tap(600.);
    scene.expect("Cannot pop page", true);
    scene.system_back();
    scene.expect("Cannot pop page", true);
    assert_eq!(
        *scene.declarations.borrow(),
        [Declaration::Home, Declaration::Blocked]
    );

    scene.declarations.borrow_mut().pop();
    apply_declarations(&scene.inner, &scene.declarations, &scene.parent_guard, None);
    scene.host.present();
    scene.expect("Home page", false);
}

/// navigator_test.dart:5946
#[test]
fn initial_declarative_back_ownership_uses_the_existing_stack() {
    let mut scene = PageScene::new(vec![Declaration::Home, Declaration::One], false);
    scene.expect("Page one", true);
    scene.system_back();
    scene.expect("Home page", false);
    assert_eq!(*scene.declarations.borrow(), [Declaration::Home]);
}

/// navigator_test.dart:6032
#[test]
fn an_explicitly_allowed_page_reports_one_invocation_for_each_system_and_ui_pop() {
    let mut scene = PageScene::new(vec![Declaration::Home], true);
    let callbacks = scene.allowed_callbacks.as_ref().unwrap().clone();
    scene.expect("Home page", false);
    assert_eq!(callbacks.get(), 0);

    scene.host.tap(667.);
    scene.expect("Can pop page", true);
    assert_eq!(callbacks.get(), 0);
    scene.system_back();
    scene.expect("Home page", false);
    assert_eq!(callbacks.get(), 1);

    scene.host.tap(667.);
    scene.expect("Can pop page", true);
    assert_eq!(callbacks.get(), 1);
    scene.host.tap(200.);
    scene.expect("Home page", false);
    assert_eq!(callbacks.get(), 2);
}
