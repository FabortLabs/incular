//! Android host Back ownership as a property of the mounted route tree.

use std::{cell::RefCell, rc::Rc};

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
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &navigator,
            &runtime.spawner().scope(),
        )));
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
