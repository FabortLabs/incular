//! Mounted layout and lifetime edges for Flutter 3.50 Hero flights.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size, ValueNotifier, time::Instant};
use incular_navigation::{
    HeroController, HeroControllerScope, Navigator, Page, PageKey, PageRouteBuilder, Route,
};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Align, Alignment, Center, ColoredBox, Curve, Directionality, Hero, SizedBox, Stack, Text,
    ValueListenableBuilder, Widget, internal::Key,
};

const HOME: Color = Color::rgba(26, 101, 208, 255);
const MIDDLE: Color = Color::rgba(169, 49, 186, 255);
const LAST: Color = Color::rgba(240, 116, 26, 255);
const FLIGHT: Color = Color::rgba(22, 132, 78, 255);

const VIEW: Size = Size {
    width: 800.,
    height: 700.,
};

fn paints(list: &DisplayList, expected: Color) -> bool {
    list.expanded()
        .commands()
        .iter()
        .any(|command| match command {
            PaintCommand::Rect { color, .. } => *color == expected,
            PaintCommand::RRect {
                brush: Brush::Solid(color),
                ..
            } => *color == expected,
            _ => false,
        })
}

fn page(key: &'static str, color: Color, alignment: Alignment) -> Widget {
    let endpoint = Widget::from(SizedBox::square(100.)).with_key(key);
    let endpoint = ColoredBox::new(color, endpoint);
    let hero = Hero::new("image", endpoint)
        .curve(Curve::Linear)
        .transition_on_user_gestures(true)
        .flight_shuttle_builder(|_, _| {
            Widget::from(ColoredBox::new(FLIGHT, SizedBox::expand())).with_key("shuttle")
        });
    Align::new(alignment, hero).into()
}

struct Scene {
    nav: Navigator,
    runtime: Runtime,
    outlet: Rc<RefCell<RouteOutlet>>,
    height: ValueNotifier<f32>,
    start: Instant,
}

impl Scene {
    fn mount(nav: Navigator) -> Self {
        let height = ValueNotifier::new(600.);
        let controller = HeroController::new();
        let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &nav,
            &runtime.spawner().scope(),
        )));
        let navigator = Widget::from(HeroControllerScope::new(
            controller,
            outlet.borrow().widget(),
        ));
        let host = ValueListenableBuilder::new(height.clone(), move |_, height, _| {
            Align::new(
                Alignment::TOP_LEFT,
                SizedBox::new()
                    .width(400.)
                    .height(height)
                    .child(navigator.clone()),
            )
            .into()
        });
        runtime
            .schedule_update(
                runtime.tree().root().unwrap(),
                Stack::new([Widget::from(Directionality::new(TextDirection::Ltr, host))]).into(),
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
            height,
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

    fn dimensions(&self, key: &str) -> Option<Size> {
        let tree = self.runtime.tree();
        tree.element_geometry(tree.element_with_key(&Key::from(key))?)
            .map(|(_transform, size)| size)
    }
}

/// heroes_test.dart:3317
#[test]
fn a_back_swipe_measures_an_unlaid_out_previous_page_before_flying() {
    let nav = Navigator::new();
    nav.set_on_did_remove_page(|_| {});
    let describe = |name, color, alignment, retain| {
        let body = page(name, color, alignment);
        let route = PageRouteBuilder::new(name, body.clone())
            .maintain_state(retain)
            .build();
        Page::new(name, body)
            .key(PageKey::new(name).unwrap())
            .presentation(route.presentation)
            .transition(route.transition)
    };
    let home = describe("home", HOME, Alignment::TOP_LEFT, true);
    nav.set_declarative_pages([home.clone()]).unwrap();
    let mut scene = Scene::mount(nav);
    assert!(paints(&scene.frame(0), HOME));

    let middle = describe("middle", MIDDLE, Alignment::TOP_LEFT, false);
    let last = describe("last", LAST, Alignment::TOP_RIGHT, true);
    scene
        .nav
        .set_declarative_pages([home, middle, last])
        .unwrap();
    scene.frame(10);
    let deep = scene.frame(340);
    assert!(paints(&deep, LAST) && !paints(&deep, MIDDLE));
    assert!(
        scene.dimensions("middle").is_none(),
        "the previous route has no retained layout"
    );

    assert!(scene.nav.handle_start_back_gesture(1.));
    scene.nav.handle_update_back_gesture_progress(0.85);
    scene.frame(350);
    assert_eq!(scene.dimensions("middle"), Some(Size::new(100., 100.)));
    scene.nav.handle_update_back_gesture_progress(0.38);
    assert!(paints(&scene.frame(366), FLIGHT));
    scene.nav.handle_commit_back_gesture();
    scene.frame(380);
    let settled = scene.frame(700);
    assert_eq!(scene.nav.current().unwrap().name, "middle");
    assert!(paints(&settled, MIDDLE) && !paints(&settled, HOME) && !paints(&settled, LAST));
    assert!(scene.dimensions("shuttle").is_none());
}

/// heroes_test.dart:3352
#[test]
fn a_pop_with_no_departing_hero_restores_the_arriving_endpoint() {
    let nav = Navigator::new();
    nav.push(Route::new("home", page("home", HOME, Alignment::TOP_LEFT)));
    let mut scene = Scene::mount(nav);
    assert!(paints(&scene.frame(0), HOME));
    let shows_hero = ValueNotifier::new(true);
    let body = ValueListenableBuilder::new(shows_hero.clone(), |_, visible, _| {
        if visible {
            page("last", LAST, Alignment::TOP_RIGHT)
        } else {
            SizedBox::expand().into()
        }
    });
    scene.nav.push(PageRouteBuilder::new("last", body).build());
    scene.frame(10);
    assert!(paints(&scene.frame(20), FLIGHT));
    assert!(paints(&scene.frame(350), LAST));

    assert!(shows_hero.set_value(false));
    assert!(!paints(&scene.frame(366), LAST));
    assert!(scene.dimensions("last").is_none());
    scene.nav.pop().unwrap();
    scene.frame(380);
    let settled = scene.frame(700);
    assert!(paints(&settled, HOME) && !paints(&settled, FLIGHT));
    assert_eq!(scene.dimensions("home"), Some(Size::new(100., 100.)));
}

/// heroes_test.dart:3911
#[test]
fn an_ordinary_hero_inside_zero_tight_constraints_has_zero_area() {
    let inner = Widget::from(Hero::new("imageHero", Text::new("X"))).with_key("hero");
    let root = Directionality::new(
        TextDirection::Ltr,
        Center::new(SizedBox::new().width(0.).height(0.).child(inner)),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
    let tree = runtime.tree();
    let hero = tree.element_with_key(&Key::from("hero")).unwrap();
    let (position, size) = tree.element_geometry(hero).unwrap();
    assert_eq!(size, Size::ZERO);
    assert_eq!(
        position.transform_point(Offset::ZERO),
        Offset::new(400., 350.)
    );
    tree.verify_invariants().unwrap();
}

/// heroes_test.dart:3925
#[test]
fn shrinking_the_navigator_during_flight_preserves_the_shuttle_size_and_element() {
    let nav = Navigator::new();
    nav.push(Route::new("left", page("left", HOME, Alignment::TOP_LEFT)));
    let mut scene = Scene::mount(nav);
    assert!(paints(&scene.frame(0), HOME));
    scene.nav.push(
        PageRouteBuilder::new("right", page("right", LAST, Alignment::TOP_RIGHT))
            .transition_duration(Duration::from_secs(1))
            .build(),
    );
    scene.frame(1);
    assert!(paints(&scene.frame(201), FLIGHT));
    let key = Key::from("shuttle");
    let existing = scene.runtime.tree().element_with_key(&key).unwrap();
    assert_eq!(scene.dimensions("shuttle"), Some(Size::new(100., 100.)));

    assert!(scene.height.set_value(500.));
    assert!(paints(&scene.frame(201), FLIGHT));
    assert_eq!(scene.runtime.tree().element_with_key(&key), Some(existing));
    assert_eq!(scene.dimensions("shuttle"), Some(Size::new(100., 100.)));
    assert!(paints(&scene.frame(1020), LAST));
    assert!(scene.dimensions("shuttle").is_none());
}

/// heroes_test.dart:1675
#[test]
fn a_retained_hero_child_keeps_its_state_visible_during_both_flights() {
    use incular_widgets::{StateSetter, StatefulBuilder};

    let mount_setter: Rc<RefCell<Option<StateSetter>>> = Rc::default();
    let hero_page = |size, is_home| {
        let mount_setter = mount_setter.clone();
        let child = StatefulBuilder::new(move |_, setter| {
            if is_home {
                mount_setter.replace(Some(setter));
            }
            Widget::with_mounted_value(
                || "456".to_owned(),
                |text, _| Text::new(text.clone()).into(),
            )
        });
        let content = Center::new(Hero::new(
            "stateful",
            SizedBox::new().width(size).height(size).child(child),
        ));
        Directionality::new(TextDirection::Ltr, content)
    };
    let nav = Navigator::new();
    nav.push(Route::new("home", hero_page(100., true)));
    let mut scene = Scene::mount(nav);
    let visible_label = |scene: &Scene| {
        scene
            .runtime
            .tree()
            .semantics()
            .iter()
            .filter(|(_, node)| node.label.as_deref() == Some("456"))
            .count()
    };
    scene.frame(0);
    assert_eq!(visible_label(&scene), 1);
    let original = mount_setter.borrow().as_ref().unwrap().clone();
    assert!(
        original.set_state(|| {}),
        "source handle is mounted before navigation"
    );

    scene
        .nav
        .push(PageRouteBuilder::new("next", hero_page(200., false)).build());
    scene.frame(10);
    scene.frame(110);
    assert_eq!(visible_label(&scene), 1);
    assert!(
        original.set_state(|| {}),
        "the source retains its mounted state in the push placeholder"
    );
    scene.frame(330);
    assert_eq!(visible_label(&scene), 1);

    scene.nav.pop().unwrap();
    scene.frame(350);
    scene.frame(450);
    assert_eq!(visible_label(&scene), 1);
    scene.frame(680);
    assert_eq!(scene.nav.current().unwrap().name, "home");
    assert_eq!(visible_label(&scene), 1);
}
