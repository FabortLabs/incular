//! Framework visibility from page_transitions_test.dart, not Material pixel style.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_navigation::{
    HeroController, HeroControllerScope, Navigator, OverlayEntry, PageRouteBuilder, Route,
    RouteRegistry,
};
use incular_rendering::{Brush, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Directionality, SizedBox, Widget, internal::Key};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const HOME: Color = Color::from_argb32(0xffcc1010);
const SETTINGS: Color = Color::from_argb32(0xff10cc10);
const OVERLAY: Color = Color::from_argb32(0xff1010cc);

fn page(color: Color, key: &'static str) -> Widget {
    Widget::box_(Size::new(40., 40.), color).with_key(key)
}

#[test]
fn forward_overlay_and_reverse_routes_paint_only_when_onstage() {
    let navigator = Navigator::new();
    let named = RouteRegistry::new();
    named.set_on_generate_route(|settings| {
        let name = settings.name_option()?;
        let child = match name {
            "/" => page(HOME, "home"),
            "/settings" => page(SETTINGS, "settings"),
            _ => return None,
        };
        Some(
            PageRouteBuilder::new(name, child)
                .settings(settings.clone())
                .build(),
        )
    });
    let home = named.navigate(&navigator, "/").unwrap();
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, SizedBox::expand()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    runtime
        .register_builder(runtime.tree().root().unwrap(), {
            let outlet = outlet.clone();
            let hero_controller = HeroController::new();
            move || {
                Directionality::new(
                    TextDirection::Ltr,
                    HeroControllerScope::new(hero_controller.clone(), outlet.borrow().widget()),
                )
                .into()
            }
        })
        .unwrap();
    let start = Instant::now();
    let constraints = Constraints::tight(VIEW);
    runtime.run_frame_at(constraints, start).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();

    let frame = |runtime: &mut Runtime, millis: u64| {
        let (list, _) = RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            start + Duration::from_millis(millis),
        )
        .unwrap();
        runtime.tree().verify_invariants().unwrap();
        list.expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { color, .. }
                | PaintCommand::RRect {
                    brush: Brush::Solid(color),
                    ..
                } if [HOME, SETTINGS, OVERLAY].contains(color) => Some(*color),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(frame(&mut runtime, 0), [HOME]);
    assert!(!navigator.can_pop());
    let settings = named.navigate(&navigator, "/settings").unwrap();
    assert!(navigator.can_pop());
    assert_eq!(frame(&mut runtime, 1), [HOME]);
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("settings"))
            .is_some()
    );
    assert_eq!(frame(&mut runtime, 17), [HOME, SETTINGS]);
    assert_eq!(frame(&mut runtime, 1017), [SETTINGS]);

    let overlay = navigator.push(
        Route::new("/overlay", SizedBox::shrink())
            .overlay([OverlayEntry::new(page(OVERLAY, "overlay"))]),
    );
    assert_eq!(frame(&mut runtime, 1018), [SETTINGS, OVERLAY]);
    assert_eq!(frame(&mut runtime, 2018), [SETTINGS, OVERLAY]);
    assert!(navigator.can_pop());
    assert_eq!(navigator.pop().unwrap().id, overlay);
    assert_eq!(frame(&mut runtime, 2019), [SETTINGS]);
    assert_eq!(frame(&mut runtime, 3019), [SETTINGS]);
    assert!(navigator.can_pop());

    assert_eq!(navigator.pop().unwrap().id, settings);
    let _ = frame(&mut runtime, 3020);
    assert_eq!(frame(&mut runtime, 3020), [HOME, SETTINGS]);
    assert_eq!(frame(&mut runtime, 4020), [HOME]);
    assert_eq!(navigator.current().unwrap().id, home);
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::from("settings"))
            .is_none()
    );
    assert!(!navigator.can_pop());
}
