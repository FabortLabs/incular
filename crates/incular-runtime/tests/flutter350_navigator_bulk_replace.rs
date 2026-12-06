use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_animation::LinearTween;
use incular_config::Constraints;
use incular_core::{Color, Offset, Size, time::Instant};
use incular_navigation::{
    HeroController, NavigationEvent, Navigator, NavigatorObserver, NavigatorObserverCallbacks,
    PageRouteBuilder, Route, RouteRegistry,
};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Hero, Positioned, SlideTransition, Stack, Widget, internal::Key};

const VIEW: Size = Size {
    width: 300.,
    height: 250.,
};
const TILE: Size = Size {
    width: 24.,
    height: 18.,
};
const HOME: Color = Color::rgba(141, 12, 23, 255);
const A: Color = Color::rgba(19, 141, 25, 255);
const B: Color = Color::rgba(22, 21, 142, 255);
const SHUTTLE: Color = Color::rgba(153, 117, 32, 255);

fn route(name: &str, child: Widget) -> Route {
    PageRouteBuilder::new(name, child)
        .transitions_builder(|animation, _, child| {
            SlideTransition::from_animation(
                animation.clone().drive(LinearTween {
                    begin: Offset::new(0., 0.25),
                    end: Offset::ZERO,
                }),
                child,
            )
        })
        .build()
}

fn tile(name: &'static str, color: Color, hero: bool, x: f32, y: f32) -> Widget {
    let marker = Widget::box_(TILE, color).with_key(name);
    let marker = if hero {
        Hero::new("flight", marker)
            .flight_shuttle_builder(|_, _| Widget::box_(TILE, SHUTTLE).with_key("shuttle"))
            .into()
    } else {
        marker
    };
    Stack::new([Widget::from(Positioned::new(marker).left(x).top(y))])
        .fit(incular_widgets::StackFit::Expand)
        .into()
}

fn paints(list: &DisplayList, color: Color) -> bool {
    list.expanded().commands().iter().any(|command| {
        matches!(
            command, PaintCommand::Rect { color: actual, .. } if *actual == color
        )
    })
}

struct Host {
    navigator: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    start: Instant,
}

impl Host {
    fn new(root: Widget) -> Self {
        Self::with_observers(root, [])
    }

    fn with_observers(
        root: Widget,
        observers: impl IntoIterator<Item = NavigatorObserver>,
    ) -> Self {
        let navigator = Navigator::new();
        let controller = HeroController::new();
        controller.attach(&navigator);
        navigator.push(route("/", root));
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(
            RouteOutlet::new(&navigator, &runtime.spawner().scope()).with_observers(observers),
        ));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                move || Stack::new([outlet.borrow().widget(), controller.overlay()]).into()
            })
            .unwrap();
        let start = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(VIEW), start)
            .unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let mut host = Self {
            navigator,
            runtime,
            outlet,
            start,
        };
        host.frame(1);
        host
    }

    fn frame(&mut self, millis: u64) -> DisplayList {
        RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            Constraints::tight(VIEW),
            self.start + Duration::from_millis(millis),
        )
        .unwrap()
        .0
    }

    fn origin(&self, marker: &str) -> Option<Offset> {
        let tree = self.runtime.tree();
        let id = tree.element_with_key(&Key::from(marker))?;
        Some(tree.element_geometry(id)?.0.transform_point(Offset::ZERO))
    }
}

#[test]
fn bulk_removal_keeps_the_previous_route_painted_during_the_incoming_slide() {
    let mut host = Host::new(tile("home", HOME, false, 0., 0.));
    host.navigator
        .push(route("/a", tile("a", A, false, 0., 0.)));
    host.frame(16);
    host.frame(350);
    host.navigator
        .push_and_remove_until(route("/b", tile("b", B, false, 0., 0.)), |_| false);
    host.frame(366);
    let mid = host.frame(466);
    assert!(paints(&mid, A) && paints(&mid, B));
    assert!(host.origin("b").unwrap().y > 0.);
    let end = host.frame(710);
    assert!(paints(&end, B) && !paints(&end, A) && !paints(&end, HOME));
    assert_eq!(host.origin("b"), Some(Offset::ZERO));
}

fn verify_hero(preceding_has_hero: bool) {
    let mut host = Host::new(tile("home", HOME, !preceding_has_hero, 0., 0.));
    host.navigator
        .push(route("/a", tile("a", A, preceding_has_hero, 0., 0.)));
    host.frame(16);
    host.frame(350);
    host.navigator
        .push_and_remove_until(route("/b", tile("b", B, true, 100., 100.)), |route| {
            route.name == "/"
        });
    host.frame(366);
    let inflight = host.frame(382);
    if preceding_has_hero {
        let position = host
            .origin("shuttle")
            .expect("the outgoing top is the hero source");
        assert!(position.x > 0. && position.x < 100., "{position:?}");
        assert!(position.y > 0. && position.y < 100., "{position:?}");
        assert!(paints(&inflight, SHUTTLE));
    } else {
        assert!(host.origin("shuttle").is_none());
        assert!(!paints(&inflight, SHUTTLE));
        let destination = host.origin("b").unwrap();
        assert_eq!(destination.x, 100.);
        assert!(destination.y > 100.);
    }
    host.frame(1400);
    let end = host.frame(1416);
    assert!(host.origin("a").is_none() && host.origin("shuttle").is_none());
    assert!(paints(&end, B) && !paints(&end, A) && !paints(&end, SHUTTLE));
    assert_eq!(host.origin("b"), Some(Offset::new(100., 100.)));
}

#[test]
fn bulk_removal_hero_uses_the_preceding_route_even_if_it_is_removed() {
    verify_hero(true);
}

#[test]
fn bulk_removal_hero_does_not_use_the_older_predicate_match() {
    verify_hero(false);
}

#[derive(Default, Clone)]
struct BulkObserver(Rc<RefCell<Vec<String>>>);

impl BulkObserver {
    fn record(&self, route: &Route, action: &str, previous: Option<&Route>) {
        let name = route.settings.name_option().unwrap();
        let previous = previous
            .and_then(|route| route.settings.name_option())
            .unwrap_or("null");
        self.0
            .borrow_mut()
            .push(format!("{name} {action}, previous route: {previous}"));
    }
}

impl NavigatorObserverCallbacks for BulkObserver {
    fn did_push(&self, route: &Route, previous: Option<&Route>) {
        self.record(route, "pushed", previous);
    }

    fn did_remove(&self, route: &Route, previous: Option<&Route>) {
        self.record(route, "removed", previous);
    }
}

/// widgets/navigator_replacement_test.dart:47
#[test]
fn bulk_removal_callbacks_keep_top_down_order_and_the_surviving_predecessor() {
    let methods = BulkObserver::default();
    let mut host = Host::with_observers(
        tile("home", HOME, false, 0., 0.),
        [NavigatorObserver::from_callbacks(methods.clone())],
    );
    let log = Rc::new(RefCell::new(Vec::new()));
    let _subscription = host.navigator.observe({
        let log = log.clone();
        move |event| {
            let value = match event {
                NavigationEvent::Pushed { route, .. } => format!("push {}", route.name),
                NavigationEvent::Removed { route, previous } => format!(
                    "remove {}, below {}",
                    route.name,
                    previous.map_or_else(|| "none".to_owned(), |route| route.name),
                ),
                NavigationEvent::ActiveRouteChanged {
                    previous: Some(previous),
                    current: Some(current),
                } => format!("change {} to {}", previous.name, current.name),
                _ => return,
            };
            log.borrow_mut().push(value);
        }
    });
    let registry = RouteRegistry::new();
    registry.set_on_generate_route(|settings| {
        let label = settings.name_option()?;
        let (key, color) = match label {
            "/" => ("home", HOME),
            "/a" => ("a", A),
            "/b" => ("b", B),
            _ => return None,
        };
        Some(route(label, tile(key, color, false, 0., 0.)))
    });
    registry.navigate(&host.navigator, "/a").unwrap();
    host.frame(16);
    host.frame(350);
    assert!(host.origin("home").is_some() && host.origin("a").is_some());
    registry
        .navigate_and_remove_until(&host.navigator, "/b", |_| false)
        .unwrap();
    host.frame(366);
    host.frame(710);
    assert!(
        host.origin("home").is_none() && host.origin("a").is_none() && host.origin("b").is_some()
    );
    assert_eq!(
        *log.borrow(),
        [
            "push /a",
            "change / to /a",
            "push /b",
            "remove /a, below none",
            "remove /, below none",
            "change /a to /b",
        ]
    );
    assert_eq!(
        methods.0.take(),
        [
            "/a pushed, previous route: /",
            "/b pushed, previous route: /a",
            "/a removed, previous route: null",
            "/ removed, previous route: null",
        ],
    );
    log.borrow_mut().clear();
    registry.navigate(&host.navigator, "/").unwrap();
    host.frame(726);
    host.frame(1070);
    assert!(host.origin("home").is_some() && host.origin("b").is_some());
    registry
        .navigate_and_remove_until(&host.navigator, "/a", |route| route.name == "/b")
        .unwrap();
    host.frame(1086);
    host.frame(1430);
    assert!(
        host.origin("home").is_none() && host.origin("a").is_some() && host.origin("b").is_some()
    );
    assert_eq!(
        *log.borrow(),
        [
            "push /",
            "change /b to /",
            "push /a",
            "remove /, below /b",
            "change / to /a",
        ]
    );
    assert_eq!(
        methods.0.take(),
        [
            "/ pushed, previous route: /b",
            "/a pushed, previous route: /",
            "/ removed, previous route: /b",
        ],
    );
}
