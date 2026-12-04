use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Rect, Size, time::Instant};
use incular_image::ImageHandle;
use incular_navigation::{HeroController, HeroControllerScope, Navigator, PageRouteBuilder, Route};
use incular_rendering::PaintCommand;
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    Align, Alignment, CrossAxisAlignment, Curve, Directionality, Hero, Image, Row, SizedBox, Stack,
    Widget, internal::Key,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

/// heroes_test.dart:3202
#[test]
fn an_intrinsic_image_and_its_row_neighbor_stay_aligned_on_a_nearly_complete_swipe() {
    // The original explicitly finishes resolving its square asset before the
    // push. A real decoded handle gives this fixture the same ready image.
    let image = ImageHandle::from_rgba8(24, 24, vec![255; 24 * 24 * 4]).unwrap();
    let bitmap = |key| Widget::from(Image::new(image.clone())).with_key(key);
    let source = Hero::new(
        "image hero",
        SizedBox::new().width(100.).child(bitmap("home image")),
    )
    .curve(Curve::Linear)
    .transition_on_user_gestures(true);
    let home = Widget::from(
        Row::new([
            Widget::from(source),
            Widget::from(SizedBox::square(10.)).with_key("neighbor"),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Start),
    )
    .with_key("home row");
    let dest = Align::new(
        Alignment::TOP_LEFT,
        Hero::new("image hero", bitmap("details image"))
            .curve(Curve::Linear)
            .transition_on_user_gestures(true),
    );
    let nav = Navigator::new();
    nav.push(Route::new("home", home));
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &nav,
        &runtime.spawner().scope(),
    )));
    let root = HeroControllerScope::new(HeroController::new(), outlet.borrow().widget());
    runtime
        .schedule_update(
            runtime.tree().root().unwrap(),
            Stack::new([Widget::from(Directionality::new(TextDirection::Ltr, root))]).into(),
        )
        .unwrap();
    let start = Instant::now();
    let constraints = Constraints::tight(VIEW);
    runtime.run_frame_at(constraints, start).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let frame = |runtime: &mut Runtime, ms| {
        let (paint, _) = RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            start + Duration::from_millis(ms),
        )
        .unwrap();
        runtime.tree().verify_invariants().unwrap();
        paint
    };
    let rect = |runtime: &Runtime, key| {
        let tree = runtime.tree();
        let id = tree.element_with_key(&Key::from(key)).unwrap();
        let (transform, size) = tree.element_geometry(id).unwrap();
        Rect::from_origin_size(transform.transform_point(Offset::ZERO), size)
    };
    let before = frame(&mut runtime, 0);
    assert!(
        before
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::Image { .. }))
    );
    let original = rect(&runtime, "home image");
    assert_eq!(original.size, Size::new(100., 100.));
    assert_eq!(original.origin, rect(&runtime, "home row").origin);
    assert_eq!(
        original.origin.x + original.size.width,
        rect(&runtime, "neighbor").origin.x
    );

    nav.push(PageRouteBuilder::new("details", dest).build());
    frame(&mut runtime, 10);
    assert!(nav.handle_start_back_gesture(1.));
    nav.handle_update_back_gesture_progress(0.00001);
    frame(&mut runtime, 11);
    let home = rect(&runtime, "home image");
    assert!((home.origin.x - original.origin.x).abs() < 0.01);
    assert!((home.origin.y - original.origin.y).abs() < 0.01);
    assert!((home.size.width - 100.).abs() < 0.01 && (home.size.height - 100.).abs() < 0.01);
    assert!((home.origin.x + home.size.width - rect(&runtime, "neighbor").origin.x).abs() < 0.01);
    nav.handle_commit_back_gesture();
    frame(&mut runtime, 12);
    frame(&mut runtime, 330);
    assert_eq!(nav.current().unwrap().name, "home");
    assert_eq!(rect(&runtime, "home image"), original);
}

#[cfg(debug_assertions)]
#[test]
fn a_hero_controller_reports_one_lifetime_even_when_cloned() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = MemoryAllocations::current().add_listener({
        let events = events.clone();
        move |event| {
            if event.class_name == "HeroController" {
                events.borrow_mut().push(event);
            }
        }
    });
    let controller = HeroController::new();
    let same = controller.clone();
    drop(controller);
    assert_eq!(
        events
            .borrow()
            .iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>(),
        [ObjectEventKind::Created]
    );
    drop(same);
    let events = events.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].id, events[1].id);
    assert_eq!(events[1].library, "widgets");
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
}
