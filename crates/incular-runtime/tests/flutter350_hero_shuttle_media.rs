use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, EdgeInsets, RuntimeEnvironment};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_navigation::{HeroController, HeroControllerScope, Navigator, PageRouteBuilder};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Builder, ColoredBox, Curve, Hero, MediaQuery, Positioned, SizedBox, Stack, Widget,
    internal::Key,
};

const MARK: Color = Color::rgba(212, 33, 95, 255);
const VIEW: Size = Size {
    width: 400.,
    height: 300.,
};

fn media(padding: f32, inset: f32) -> RuntimeEnvironment {
    RuntimeEnvironment {
        viewport: VIEW,
        safe_insets: EdgeInsets {
            top: padding,
            ..EdgeInsets::ZERO
        },
        view_padding: EdgeInsets {
            top: 50.,
            ..EdgeInsets::ZERO
        },
        view_insets: EdgeInsets {
            top: inset,
            ..EdgeInsets::ZERO
        },
        ..Default::default()
    }
}

fn marker(name: &'static str) -> Widget {
    let dot = Widget::from(ColoredBox::new(MARK, SizedBox::square(6.)))
        .with_key(Key::String(format!("{name} marker")));
    let body = Builder::new(move |context| {
        let media = MediaQuery::of(context);
        Stack::new([Widget::from(
            Positioned::new(dot.clone())
                .left(media.view_insets.top)
                .top(media.safe_insets.top),
        )])
        .into()
    });
    Widget::from(SizedBox::new().width(160.).height(160.).child(body))
        .with_key(Key::String(format!("{name} body")))
}

fn page(name: &'static str, data: RuntimeEnvironment, custom: bool) -> Widget {
    let hero = Hero::new("safe padding", marker(name))
        .curve(Curve::Linear)
        .reverse_curve(Some(Curve::Linear));
    let hero = if custom {
        hero.flight_shuttle_builder(|_, _| marker("custom"))
    } else {
        hero
    };
    let x = if name == "home" { 10. } else { 100. };
    let content = Stack::new([Widget::from(Positioned::new(hero).left(x).top(20.))]);
    MediaQuery::new(data, content).into()
}

fn marker_offset(runtime: &Runtime, name: &str) -> Offset {
    let tree = runtime.tree();
    let origin = |kind| {
        let key = Key::String(format!("{name} {kind}"));
        let element = tree
            .element_with_key(&key)
            .unwrap_or_else(|| panic!("missing {key:?}"));
        tree.element_geometry(element)
            .unwrap()
            .0
            .transform_point(Offset::ZERO)
    };
    origin("marker") - origin("body")
}

fn verify_media(custom: bool) {
    let nav = Navigator::new();
    nav.push(PageRouteBuilder::new("home", page("home", media(12., 7.), custom)).build());
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &nav,
        &runtime.spawner().scope(),
    )));
    let controller = HeroController::new();
    let app = MediaQuery::new(
        media(3., 5.),
        HeroControllerScope::new(controller, outlet.borrow().widget()),
    );
    runtime
        .schedule_update(
            runtime.tree().root().unwrap(),
            Stack::new([Widget::from(app)]).into(),
        )
        .unwrap();
    let clock = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(VIEW), clock)
        .unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let frame = |runtime: &mut Runtime, millis| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            Constraints::tight(VIEW),
            clock + Duration::from_millis(millis),
        )
        .unwrap();
        runtime.tree().verify_invariants().unwrap();
    };
    let sample = |runtime: &Runtime, route: &str, inset, padding| {
        let (route, inset, padding) = if custom {
            ("custom", 5., 3.)
        } else {
            (route, inset, padding)
        };
        assert_eq!(marker_offset(runtime, route), Offset::new(inset, padding));
    };

    frame(&mut runtime, 0);
    assert_eq!(marker_offset(&runtime, "home"), Offset::new(7., 12.));
    nav.push(PageRouteBuilder::new("detail", page("detail", media(36., 44.), custom)).build());
    frame(&mut runtime, 1);
    frame(&mut runtime, 1);
    sample(&runtime, "detail", 44., 12.);
    frame(&mut runtime, 151);
    sample(&runtime, "detail", 44., 24.);
    frame(&mut runtime, 302);
    assert_eq!(marker_offset(&runtime, "detail"), Offset::new(44., 36.));

    nav.pop().unwrap();
    frame(&mut runtime, 310);
    frame(&mut runtime, 310);
    sample(&runtime, "home", 7., 36.);
    frame(&mut runtime, 460);
    sample(&runtime, "home", 7., 24.);
    frame(&mut runtime, 611);
    assert_eq!(marker_offset(&runtime, "home"), Offset::new(7., 12.));
}

#[test]
fn default_shuttle_interpolates_the_safe_padding_and_uses_the_arrivals_other_media_values() {
    verify_media(false);
}

#[test]
fn custom_shuttle_still_inherits_ambient_overlay_media() {
    verify_media(true);
}
