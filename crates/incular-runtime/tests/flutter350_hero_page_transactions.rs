//! Flutter 3.50 Hero source selection across live Navigator page changes.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_navigation::{
    HeroController, HeroControllerScope, Navigator, Page, PageKey, PageRouteBuilder, Route,
};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Center, ColoredBox, Curve, GlobalKey, Hero, SizedBox, Stack, Widget, internal::Key,
};

const OLD: Color = Color::rgba(24, 101, 208, 255);
const NEW: Color = Color::rgba(217, 83, 35, 255);
const OTHERS: Color = Color::rgba(194, 148, 35, 255);
const FLIGHT: Color = Color::rgba(19, 125, 72, 255);
const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn paints(list: &DisplayList, color: Color) -> bool {
    list.expanded()
        .commands()
        .iter()
        .any(|command| match command {
            PaintCommand::Rect { color: actual, .. } => *actual == color,
            PaintCommand::RRect {
                brush: Brush::Solid(actual),
                ..
            } => *actual == color,
            _ => false,
        })
}

fn center_hero(size: f32, color: Color, key: &str) -> Widget {
    let endpoint = Widget::from(ColoredBox::new(color, SizedBox::square(size))).with_key(key);
    let hero = Hero::new("page hero", endpoint)
        .curve(Curve::Linear)
        .flight_shuttle_builder(|_, _| {
            Widget::from(ColoredBox::new(FLIGHT, SizedBox::expand())).with_key("shuttle")
        });
    Center::new(hero).into()
}

struct Scene {
    nav: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    start: Instant,
}

impl Scene {
    fn mount(nav: Navigator) -> Self {
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        let scoped = HeroControllerScope::new(HeroController::new(), outlet.borrow().widget());
        runtime
            .schedule_update(
                runtime.tree().root().unwrap(),
                Stack::new([Widget::from(scoped)]).into(),
            )
            .unwrap();
        let start = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(VIEW), start)
            .unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        Self {
            nav,
            runtime,
            outlet,
            start,
        }
    }

    fn frame(&mut self, ms: u64) -> DisplayList {
        let list = RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            Constraints::tight(VIEW),
            self.start + Duration::from_millis(ms),
        )
        .unwrap()
        .0;
        self.runtime.tree().verify_invariants().unwrap();
        list
    }

    fn size(&self, key: &str) -> Option<Size> {
        let tree = self.runtime.tree();
        let element = tree.element_with_key(&Key::from(key))?;
        tree.element_geometry(element).map(|(_, size)| size)
    }

    fn verify_small_hero_flight(&mut self, start: u64) {
        let initial = self.frame(start);
        assert!(paints(&initial, OLD));
        assert!(!paints(&initial, NEW) && !paints(&initial, FLIGHT));
        assert_eq!(self.size("small").unwrap(), Size::new(100., 100.));
        assert!(paints(&self.frame(start), FLIGHT));
        assert_eq!(self.size("shuttle").unwrap(), Size::new(200., 200.));
        let middle = self.frame(start + 100);
        assert!(paints(&middle, FLIGHT));
        assert!(!paints(&middle, OLD) && !paints(&middle, NEW));
        let size = self.size("shuttle").unwrap();
        assert!((size.width - 166.66667).abs() < 0.03 && (size.height - 166.66667).abs() < 0.03);
        let settled = self.frame(start + 320);
        assert!(paints(&settled, NEW) && !paints(&settled, OLD) && !paints(&settled, FLIGHT));
        assert!(self.size("shuttle").is_none());
        assert_eq!(self.size("small"), Some(Size::new(100., 100.)));
    }
}

fn declaration(name: &str, child: Widget) -> Page {
    let transition = PageRouteBuilder::new(name, child.clone())
        .build()
        .transition;
    Page::new(name, child)
        .key(PageKey::new(name).unwrap())
        .transition(transition)
}

/// heroes_test.dart:2791
#[test]
fn push_replacement_measures_the_old_hero_then_flies_to_the_new_one() {
    let nav = Navigator::new();
    nav.push(Route::new("large", center_hero(200., OLD, "large")));
    let mut scene = Scene::mount(nav);
    assert!(paints(&scene.frame(0), OLD));
    assert!(
        scene
            .nav
            .replace(PageRouteBuilder::new("small", center_hero(100., NEW, "small")).build(),)
            .is_some()
    );
    scene.verify_small_hero_flight(10);
    assert!(scene.size("large").is_none());
}

/// heroes_test.dart:2873
#[test]
fn adding_two_pages_only_pairs_the_existing_top_with_the_new_top() {
    let nav = Navigator::new();
    nav.set_on_did_remove_page(|_| {});
    let large = declaration("large", center_hero(200., OLD, "large"));
    nav.set_declarative_pages([large.clone()]).unwrap();
    let mut scene = Scene::mount(nav);
    assert!(paints(&scene.frame(0), OLD));
    scene
        .nav
        .set_declarative_pages([
            large,
            declaration("huge", center_hero(1000., OTHERS, "large distractor")),
            declaration("small", center_hero(100., NEW, "small")),
        ])
        .unwrap();
    scene.verify_small_hero_flight(10);
    assert_eq!(scene.nav.routes().len(), 3);
}

/// heroes_test.dart:2975
#[test]
fn replacing_an_unrelated_lower_page_does_not_prevent_the_top_hero_flight() {
    let nav = Navigator::new();
    nav.set_on_did_remove_page(|_| {});
    let unrelated = || Widget::from(ColoredBox::new(OTHERS, SizedBox::expand()));
    nav.set_declarative_pages([
        declaration("lower one", unrelated()),
        declaration("large", center_hero(200., OLD, "large")),
    ])
    .unwrap();
    let mut scene = Scene::mount(nav);
    assert!(paints(&scene.frame(0), OLD));
    scene
        .nav
        .set_declarative_pages([
            declaration("lower two", unrelated()),
            declaration("small", center_hero(100., NEW, "small")),
        ])
        .unwrap();
    scene.verify_small_hero_flight(10);
    assert!(scene.size("large").is_none());
    assert_eq!(scene.nav.routes()[0].name, "lower two");
}

/// heroes_test.dart:3142
#[test]
fn distinct_global_keys_keep_the_source_state_across_the_outbound_and_return_flights() {
    let source_key = GlobalKey::new();
    let destination_key = GlobalKey::new();
    let exposed = Rc::new(RefCell::new(None::<Rc<Cell<u32>>>));
    let source_stateful = Widget::with_mounted_value(|| Rc::new(Cell::new(0)), {
        let exposed = exposed.clone();
        move |value: &Rc<Cell<u32>>, _| {
            exposed.replace(Some(value.clone()));
            ColoredBox::new(OLD, SizedBox::square(200.)).into()
        }
    })
    .with_key(source_key);
    let destination_stateful = Widget::with_mounted_value(Cell::<u32>::default, |_, _| {
        ColoredBox::new(NEW, SizedBox::square(100.)).into()
    })
    .with_key(destination_key);
    let wrap = |child| Center::new(Hero::new("global", child).transition_on_user_gestures(true));
    let nav = Navigator::new();
    nav.push(Route::new("home", wrap(source_stateful)));
    let mut scene = Scene::mount(nav);
    assert!(paints(&scene.frame(0), OLD));
    let source = exposed.borrow().as_ref().unwrap().clone();
    source.set(1);
    let source_key = Key::from(source_key);
    let destination_key = Key::from(destination_key);
    let element = scene.runtime.tree().element_with_key(&source_key).unwrap();

    scene
        .nav
        .push(PageRouteBuilder::new("next", wrap(destination_stateful)).build());
    scene.frame(10);
    scene.frame(110);
    assert_eq!(
        scene.runtime.tree().element_with_key(&source_key),
        Some(element)
    );
    assert!(
        scene
            .runtime
            .tree()
            .element_with_key(&destination_key)
            .is_some()
    );
    scene.frame(330);
    assert!(Rc::ptr_eq(&source, exposed.borrow().as_ref().unwrap()));
    assert_eq!(source.get(), 1);
    scene.nav.pop().unwrap();
    scene.frame(350);
    scene.frame(450);
    let settled = scene.frame(670);
    assert!(paints(&settled, OLD) && !paints(&settled, NEW));
    assert_eq!(
        scene.runtime.tree().element_with_key(&source_key),
        Some(element)
    );
    assert!(
        scene
            .runtime
            .tree()
            .element_with_key(&destination_key)
            .is_none()
    );
    assert!(Rc::ptr_eq(&source, exposed.borrow().as_ref().unwrap()));
    assert_eq!(source.get(), 1);
}

/// heroes_test.dart:2474
#[test]
fn a_nondefault_initial_named_route_with_heroes_mounts_without_a_flight() {
    use incular_config::TextDirection;
    use incular_navigation::RouteRegistry;
    use incular_widgets::{Directionality, Text};

    let nav = Navigator::new();
    let named = RouteRegistry::new();
    named.set_on_generate_route(|settings| {
        let label = match settings.name() {
            "/" => "two",
            "/two" => "three",
            _ => return None,
        };
        let child = Directionality::new(
            TextDirection::Ltr,
            Stack::new([
                center_hero(100., NEW, label),
                Widget::from(Text::new(label)),
            ]),
        );
        Some(
            PageRouteBuilder::new(settings.name(), child)
                .settings(settings.clone())
                .build(),
        )
    });
    let report = named.initialize_named_routes(&nav, "/two").unwrap();
    assert_eq!(report.routes.len(), 2);
    let mut scene = Scene::mount(nav);
    let first = scene.frame(0);
    assert!(!paints(&first, FLIGHT));
    assert_eq!(scene.nav.current().unwrap().name, "/two");
    let has_label = |label| {
        scene
            .runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(label))
    };
    assert!(!has_label("two"));
    assert!(has_label("three"));
}
