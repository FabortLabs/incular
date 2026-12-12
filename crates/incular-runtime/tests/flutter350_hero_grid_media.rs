use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, EdgeInsets, RuntimeEnvironment, TextDirection};
use incular_core::{Offset, Size, time::Instant};
use incular_image::ImageHandle;
use incular_navigation::{HeroController, HeroControllerScope, Navigator, PageRouteBuilder, Route};
use incular_rendering::PaintCommand;
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Align, Alignment, Curve, Directionality, GridView, Hero, Image, MediaQuery, Padding, Stack,
    Widget, internal::Key,
};

const VIEW: Size = Size {
    width: 400.,
    height: 300.,
};

fn top(amount: f32) -> EdgeInsets {
    EdgeInsets {
        top: amount,
        ..EdgeInsets::ZERO
    }
}

#[test]
fn a_grid_image_does_not_jump_between_external_and_inherited_route_padding() {
    let picture = ImageHandle::from_rgba8(24, 24, vec![239; 24 * 24 * 4]).unwrap();
    let route = |home| {
        let key = if home { "home image" } else { "details image" };
        let grid = GridView::count(3, [Widget::from(Image::new(picture.clone())).with_key(key)])
            .shrink_wrap(true);
        let hero = Hero::new("grid image", grid).curve(Curve::Linear);
        let queried = MediaQuery::new(
            RuntimeEnvironment {
                viewport: VIEW,
                safe_insets: top(if home { 0. } else { 50. }),
                view_padding: top(50.),
                ..Default::default()
            },
            hero,
        );
        Align::new(
            Alignment::TOP_LEFT,
            Padding::new(top(if home { 50. } else { 0. }), queried),
        )
    };
    let nav = Navigator::new();
    nav.push(Route::new("home", route(true)));
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &nav,
        &runtime.spawner().scope(),
    )));
    let scope = HeroControllerScope::new(HeroController::new(), outlet.borrow().widget());
    runtime
        .schedule_update(
            runtime.tree().root().unwrap(),
            Stack::new([Widget::from(Directionality::new(TextDirection::Ltr, scope))]).into(),
        )
        .unwrap();
    let t = Instant::now();
    let constraints = Constraints::tight(VIEW);
    runtime.run_frame_at(constraints, t).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let check = |runtime: &mut Runtime, id, ms| {
        let (paint, _) = RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            t + Duration::from_millis(ms),
        )
        .unwrap();
        runtime.tree().verify_invariants().unwrap();
        assert_eq!(
            paint
                .expanded()
                .commands()
                .iter()
                .filter(|cmd| matches!(cmd, PaintCommand::Image { .. }))
                .count(),
            1
        );
        let tree = runtime.tree();
        let element = tree
            .element_with_key(&Key::from(id))
            .unwrap_or_else(|| panic!("missing {id} at {ms}"));
        let (transform, _) = tree.element_geometry(element).unwrap();
        let y = transform.transform_point(Offset::ZERO).y;
        assert!(
            (y - 50.).abs() < 0.1,
            "{id} at {ms}: image shifted to y={y}"
        );
    };
    check(&mut runtime, "home image", 0);
    nav.push(PageRouteBuilder::new("details", route(false)).build());
    check(&mut runtime, "home image", 1);
    for ms in [2, 76, 151, 226, 303] {
        check(&mut runtime, "details image", ms);
    }
    nav.pop().unwrap();
    RouteOutlet::present_frame_at(
        &outlet,
        &mut runtime,
        constraints,
        t + Duration::from_millis(350),
    )
    .unwrap();
    for ms in [351, 425, 500, 575, 652] {
        check(&mut runtime, "home image", ms);
    }
}

#[test]
fn a_grid_consumes_only_its_scroll_axis_and_leaves_explicit_padding_alone() {
    use incular_config::Axis;
    use incular_widgets::{Builder, SizedBox};

    let supplied = EdgeInsets {
        left: 12.,
        top: 20.,
        right: 4.,
        bottom: 10.,
    };
    let other_fields = EdgeInsets {
        left: 3.,
        top: 7.,
        right: 0.,
        bottom: 0.,
    };
    for (axis, explicit, expected, remaining) in [
        (
            Axis::Vertical,
            None,
            Offset::new(0., 20.),
            EdgeInsets {
                top: 0.,
                bottom: 0.,
                ..supplied
            },
        ),
        (
            Axis::Horizontal,
            None,
            Offset::new(12., 0.),
            EdgeInsets {
                left: 0.,
                right: 0.,
                ..supplied
            },
        ),
        (
            Axis::Vertical,
            Some(EdgeInsets {
                left: 7.,
                top: 9.,
                ..EdgeInsets::ZERO
            }),
            Offset::new(7., 9.),
            supplied,
        ),
    ] {
        let observed = Rc::new(RefCell::new(None));
        let cell = Widget::from(Builder::new({
            let observed = observed.clone();
            move |context| {
                let media = MediaQuery::of(context);
                observed.replace(Some((media.safe_insets, media.view_insets)));
                SizedBox::expand().into()
            }
        }))
        .with_key("grid cell");
        let grid = GridView::count(1, [cell])
            .scroll_direction(axis)
            .main_axis_extent(100.);
        let grid = if let Some(explicit) = explicit {
            grid.padding(explicit)
        } else {
            grid
        };
        let scoped = MediaQuery::new(
            RuntimeEnvironment {
                viewport: VIEW,
                safe_insets: supplied,
                view_insets: other_fields,
                ..Default::default()
            },
            grid,
        );
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, scoped).into()).unwrap();
        runtime.run_frame(Constraints::tight(VIEW)).unwrap();
        let tree = runtime.tree();
        let id = tree.element_with_key(&Key::from("grid cell")).unwrap();
        let position = tree
            .element_geometry(id)
            .unwrap()
            .0
            .transform_point(Offset::ZERO);
        assert_eq!(position, expected);
        assert_eq!(*observed.borrow(), Some((remaining, other_fields)));
        tree.verify_invariants().unwrap();
    }
}
