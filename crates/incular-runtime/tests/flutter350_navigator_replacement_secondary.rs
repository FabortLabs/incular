//! Flutter 3.50 named route replacement, timing and live secondary animations.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_animation::{AnimationSource, LinearTween};
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size, time::Instant};
use incular_navigation::{
    NavigationEvent, Navigator, PageRouteBuilder, RouteAnimation, RouteRegistry,
};
use incular_rendering::PaintCommand;
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Builder, Center, ColoredBox, Directionality, GestureDetector, HitTestBehavior, SizedBox,
    SlideTransition, Text, TextStyle, Widget, internal::Key,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

#[derive(Clone, Copy)]
enum Action {
    Push(&'static str),
    Replace(&'static str),
    Remove(&'static str),
    ReplaceBelow(&'static str, &'static str),
    None,
}

type Recipe = (&'static str, &'static str, Action);

fn marker_color(label: &str) -> Color {
    Color::rgba(250, label.as_bytes()[0], 173, 255)
}

fn registry(recipes: &'static [Recipe], slide: bool) -> Rc<RouteRegistry> {
    let registry = Rc::new(RouteRegistry::new());
    registry.set_on_generate_route({
        let registry = Rc::downgrade(&registry);
        move |settings| {
            let name = settings.name_option()?;
            let &(_, label, action) = recipes.iter().find(|recipe| recipe.0 == name)?;
            let child = Builder::new({
                let registry = registry.clone();
                move |context| {
                    let navigator = Navigator::of(context);
                    let registry = registry.clone();
                    GestureDetector::new(
                        SizedBox::expand().child(Center::new(
                            Widget::from(ColoredBox::new(
                                marker_color(label),
                                Text::new(label).style(TextStyle::default().font_size(16.)),
                            ))
                            .with_key(label),
                        )),
                    )
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(move || {
                        let registry = registry.upgrade().unwrap();
                        match action {
                            Action::Push(path) => {
                                registry.navigate(&navigator, path).unwrap();
                            }
                            Action::Replace(path) => {
                                registry
                                    .navigate_replacement_with_result::<()>(&navigator, path)
                                    .unwrap();
                            }
                            Action::Remove(path) => {
                                let target = navigator
                                    .routes()
                                    .into_iter()
                                    .find(|route| route.name == path)
                                    .unwrap();
                                navigator.remove_route(target.id).unwrap();
                            }
                            Action::ReplaceBelow(path, target) => {
                                let old = navigator
                                    .routes()
                                    .into_iter()
                                    .find(|route| route.name == path)
                                    .unwrap();
                                let route = PageRouteBuilder::new(
                                    target,
                                    Widget::from(Text::new(target)).with_key(target),
                                )
                                .transition_duration(Duration::ZERO)
                                .build();
                                navigator.replace_route(old.id, route).unwrap();
                            }
                            Action::None => {}
                        }
                    })
                    .into()
                }
            });
            let mut builder = PageRouteBuilder::new(name, child).settings(settings.clone());
            if slide {
                builder = builder.transitions_builder(|primary, secondary, child| {
                    let leaving = SlideTransition::from_animation(
                        secondary.clone().drive(LinearTween {
                            begin: Offset::ZERO,
                            end: Offset::new(-1., 0.),
                        }),
                        child,
                    );
                    SlideTransition::from_animation(
                        primary.clone().drive(LinearTween {
                            begin: Offset::new(1., 0.),
                            end: Offset::ZERO,
                        }),
                        leaving,
                    )
                    .into()
                });
            }
            Some(builder.build())
        }
    });
    registry
}

struct Host {
    navigator: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    clock: Instant,
}

impl Host {
    fn mount(navigator: Navigator) -> Self {
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, SizedBox::shrink()).into())
                .unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &navigator,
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
            navigator,
            runtime,
            outlet,
            clock,
        };
        host.frame(0);
        host
    }

    fn frame(&mut self, ms: u64) {
        RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            Constraints::tight(VIEW),
            self.clock + Duration::from_millis(ms),
        )
        .unwrap();
        self.runtime.tree().verify_invariants().unwrap();
    }

    fn begin(&mut self, ms: u64) {
        self.frame(ms);
        self.frame(ms);
    }

    fn settle(&mut self, start: u64) {
        self.begin(start);
        self.frame(start + 500);
        self.frame(start + 516);
    }

    fn world(&self, label: &str, center: bool) -> Offset {
        let tree = self.runtime.tree();
        let element = tree.element_with_key(&Key::from(label)).expect(label);
        let offset = if center {
            let extent = tree.element_bounds(element).unwrap().size;
            Offset::new(extent.width / 2., extent.height / 2.)
        } else {
            Offset::ZERO
        };
        tree.element_local_to_global(element, offset, None).unwrap()
    }

    fn tap(&mut self, label: &str) {
        let position = self.world(label, true);
        assert!(
            position.x >= 0. && position.x < VIEW.width,
            "tap {label} at {position:?}"
        );
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = self
                .runtime
                .handle_input(InputEvent::Pointer { phase, position });
        }
    }

    fn is_mounted(&self, label: &str) -> bool {
        self.runtime
            .tree()
            .element_with_key(&Key::from(label))
            .is_some()
    }

    fn is_visible(&mut self, label: &str) -> bool {
        // An active page barrier can hide the outgoing page from accessibility
        // while the page is still painted under the transition.
        self.runtime.tree_mut().paint().commands().iter().any(|command| {
            matches!(command, PaintCommand::Rect { color, .. } if *color == marker_color(label))
        })
    }

    fn animation(&self, name: &str) -> RouteAnimation {
        self.navigator
            .routes()
            .into_iter()
            .find(|route| route.name == name)
            .and_then(|route| route.transition.route_animation().cloned())
            .unwrap()
    }
}

static REPLACE_TWICE: &[Recipe] = &[
    ("/", "/", Action::Replace("/A")),
    ("/A", "A", Action::Replace("/B")),
    ("/B", "B", Action::None),
];

/// navigator_test.dart:1094
#[test]
fn mounted_named_replacements_show_each_new_page_without_resurrecting_the_prior_routes() {
    let nav = Navigator::new();
    let registry = registry(REPLACE_TWICE, false);
    registry.initialize_named_routes(&nav, "/").unwrap();
    let mut host = Host::mount(nav);
    host.tap("/");
    host.settle(1);
    assert!(!host.is_mounted("/") && host.is_visible("A"));
    host.tap("A");
    host.settle(550);
    assert!(!host.is_mounted("/") && !host.is_mounted("A") && host.is_visible("B"));
    assert_eq!(host.navigator.routes().len(), 1);
}

/// navigator_test.dart:1126
#[test]
fn a_secondary_animation_keeps_its_train_then_follows_the_replacement_after_history_changes() {
    let nav = Navigator::new();
    let registry = registry(
        &[
            ("/", "/", Action::Push("/A")),
            ("/A", "A", Action::Push("/B")),
            ("/B", "B", Action::Replace("/C")),
            ("/C", "C", Action::Remove("/")),
        ],
        true,
    );
    registry.initialize_named_routes(&nav, "/").unwrap();
    let mut host = Host::mount(nav);
    host.tap("/");
    host.settle(1);
    let a = host.animation("/A");
    let initial_secondary = a.secondary_animation().value();
    host.tap("A");
    host.begin(550);
    host.frame(566);
    assert!(a.secondary_animation().value() > initial_secondary);
    host.settle(567);

    host.tap("B");
    host.begin(1100);
    host.frame(1300);
    assert_eq!(a.secondary_animation().value(), 1.0);
    host.tap("C");
    host.settle(1301);
    assert!(!host.is_mounted("/") && host.is_visible("C"));
    let c = host.animation("/C");
    assert_eq!(
        a.secondary_animation().value(),
        c.primary_animation().value()
    );
    let controller = c.animation();
    controller.set_value(1.0 - controller.value());
    assert_eq!(
        a.secondary_animation().value(),
        c.primary_animation().value()
    );
}

/// navigator_test.dart:1191
#[test]
fn removing_the_replacement_mid_slide_reveals_root_and_disconnects_its_secondary_animation() {
    let nav = Navigator::new();
    let registry = registry(
        &[
            ("/", "/", Action::Push("/A")),
            ("/A", "A", Action::Replace("/B")),
            ("/B", "B", Action::Remove("/B")),
        ],
        true,
    );
    registry.initialize_named_routes(&nav, "/").unwrap();
    let mut host = Host::mount(nav);
    host.tap("/");
    host.settle(1);
    host.tap("A");
    host.begin(550);
    host.frame(750);
    assert!(host.is_visible("A") && host.is_visible("B"));
    host.tap("B");
    host.settle(751);
    assert!(host.is_visible("/"));
    assert!(!host.is_mounted("A") && !host.is_mounted("B"));
    let root = host.animation("/");
    assert_eq!(root.secondary_animation().value(), 0.0);
    assert_eq!(root.primary_animation().value(), 1.0);
}

/// navigator_test.dart:1244
#[test]
fn each_named_replacement_moves_the_visible_outgoing_page_left() {
    let nav = Navigator::new();
    let registry = registry(REPLACE_TWICE, true);
    registry.initialize_named_routes(&nav, "/").unwrap();
    let mut host = Host::mount(nav);
    let root_rest = host.world("/", false);
    host.tap("/");
    host.begin(1);
    host.frame(17);
    assert!(host.is_visible("/") && host.is_visible("A"));
    assert!(!host.is_mounted("B"));
    assert!(host.world("/", false).x < root_rest.x);

    let a_entering = host.world("A", false);
    host.settle(18);
    let a_rest = host.world("A", false);
    assert!(a_rest.x < a_entering.x);
    host.tap("A");
    host.begin(550);
    host.frame(566);
    assert!(!host.is_mounted("/"));
    assert!(host.is_visible("A") && host.is_visible("B"));
    assert!(host.world("A", false).x < a_rest.x);
}

/// navigator_test.dart:2194
#[test]
fn replacing_an_obscured_route_emits_replace_without_a_push_pop_or_removal() {
    let nav = Navigator::new();
    let registry = registry(
        &[
            ("/", "A", Action::Push("B")),
            ("B", "B", Action::Push("C")),
            ("C", "C", Action::ReplaceBelow("B", "D")),
        ],
        false,
    );
    let log = Rc::new(RefCell::new(Vec::new()));
    let _observer = nav.observe({
        let log = log.clone();
        move |event| {
            let line = match event {
                NavigationEvent::Pushed { route, previous } => format!(
                    "pushed {} (previous is {})",
                    route.name,
                    previous.as_ref().map_or("<none>", |route| &route.name)
                ),
                NavigationEvent::Replaced { route, previous } => {
                    format!("replaced {} with {}", previous.name, route.name)
                }
                NavigationEvent::Popped { route, .. } => format!("popped {}", route.name),
                NavigationEvent::Removed { route, .. } => format!("removed {}", route.name),
                _ => return,
            };
            log.borrow_mut().push(line);
        }
    });
    registry.initialize_named_routes(&nav, "/").unwrap();
    let mut host = Host::mount(nav);
    assert_eq!(log.take(), ["pushed / (previous is <none>)"]);
    host.tap("A");
    host.settle(1);
    assert_eq!(log.take(), ["pushed B (previous is /)"]);
    host.tap("B");
    host.settle(550);
    assert_eq!(log.take(), ["pushed C (previous is B)"]);
    host.tap("C");
    host.settle(1100);
    assert_eq!(log.take(), ["replaced B with D"]);
    assert!(host.is_visible("C") && host.is_mounted("D") && !host.is_mounted("B"));
}
