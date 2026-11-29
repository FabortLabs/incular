//! Paired viewport geometry through the real input and retained layout path.

use std::time::{Duration, Instant};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Rect, Size,
};
use incular_runtime::Runtime;
use incular_scroll::ScrollPhysics;
use incular_widgets::{
    Directionality, DraggableScrollableController, DraggableScrollableSheet, ListView,
    ScrollBehavior, ScrollConfiguration, Stack, Widget, internal::Key,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const LIST: Key = Key::Value(1200);
const FIRST_ROW: u64 = 1201;

fn sheet(
    minimum: f32,
    maximum: f32,
    initial: f32,
    snapping: bool,
    physics: Option<ScrollPhysics>,
) -> DraggableScrollableSheet<Widget> {
    let mut sheet = DraggableScrollableSheet::new(move |scroll| {
        let mut list = ListView::builder(500, |index| {
            Widget::box_(Size::new(800., 25.), Color::WHITE)
                .with_key(Key::Value(FIRST_ROW + index as u64))
        })
        .controller(scroll.clone())
        .item_extent(25.);
        if let Some(physics) = physics {
            list = list.physics(physics);
        }
        Widget::from(list).with_key(LIST)
    })
    .extents(minimum, maximum, initial);
    if snapping {
        sheet = sheet.snap([], Duration::from_millis(125));
    }
    sheet
}

fn with_direction(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child.into()).into()
}

fn bounds(runtime: &Runtime, key: Key) -> Rect {
    let tree = runtime.tree();
    tree.element_bounds(tree.element_with_key(&key).unwrap())
        .unwrap()
}

fn pointer(runtime: &mut Runtime, time: Instant, phase: PointerPhase, position: Offset) {
    let held = matches!(phase, PointerPhase::Down | PointerPhase::Move);
    let _ = runtime.handle_input_at(
        InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 2,
            kind: PointerDeviceKind::Touch,
            position,
            phase,
            buttons: if held { PRIMARY_POINTER_BUTTON } else { 0 },
            button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                .then_some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::default(),
        },
        time,
    );
}

fn frame(runtime: &mut Runtime, time: Instant) {
    runtime
        .run_frame_at(Constraints::tight(VIEW), time)
        .unwrap();
}

fn drag(runtime: &mut Runtime, start: Instant, start_at: Offset, dy: f32) {
    pointer(runtime, start, PointerPhase::Down, start_at);
    let end = Offset::new(start_at.x, start_at.y + dy);
    pointer(
        runtime,
        start + Duration::from_millis(16),
        PointerPhase::Move,
        end,
    );
    frame(runtime, start + Duration::from_millis(16));
    pointer(
        runtime,
        start + Duration::from_millis(516),
        PointerPhase::Up,
        end,
    );
    frame(runtime, start + Duration::from_millis(516));
    frame(runtime, start + Duration::from_millis(1_016));
}

fn expected(y: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(0., y), Size::new(800., height))
}

#[test]
fn short_and_full_maxima_both_grow_the_sheet_by_the_drag_in_pixels() {
    for maximum in [0.6, 1.] {
        let sheet = sheet(0.25, maximum, 0.25, false, None);
        let controller = sheet.controller();
        let mut runtime = Runtime::new(with_direction(sheet)).unwrap();
        let start = Instant::now();
        frame(&mut runtime, start);
        assert_eq!(bounds(&runtime, LIST), expected(450., 150.));
        let row = bounds(&runtime, Key::Value(FIRST_ROW + 5));
        let drag_from = Offset::new(20., row.origin.y + row.size.height * 0.5);
        drag(
            &mut runtime,
            start + Duration::from_millis(10),
            drag_from,
            -125.,
        );
        let actual = bounds(&runtime, LIST);
        assert!(
            (actual.origin.y - 325.).abs() < 0.001,
            "{maximum}: {actual:?}"
        );
        assert!(
            (actual.size.height - 275.).abs() < 0.001,
            "{maximum}: {actual:?}"
        );
        assert!((controller.pixels().unwrap() - 275.).abs() < 0.001);
    }
}

#[test]
fn a_snapping_sheet_does_not_move_away_from_its_initial_extent() {
    use TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    for platform in [Android, Fuchsia, Ios, Linux, MacOs, Windows] {
        let sheet = sheet(0.25, 1., 0.7, true, None);
        let controller = sheet.controller();
        let widget = ScrollConfiguration::new(with_direction(sheet))
            .behavior(ScrollBehavior::new().platform(platform));
        let mut runtime = Runtime::new(widget.into()).unwrap();
        let start = Instant::now();
        for ms in [0, 16, 150, 500, 1_000] {
            frame(&mut runtime, start + Duration::from_millis(ms));
            assert!((controller.size().unwrap() - 0.7).abs() < 1e-6);
            let actual = bounds(&runtime, LIST);
            assert!(
                (actual.size.height - 420.).abs() < 0.001,
                "{platform:?} {ms}: {actual:?}"
            );
            assert!(
                (actual.origin.y - 180.).abs() < 0.001,
                "{platform:?} {ms}: {actual:?}"
            );
        }
    }
}

#[test]
fn disabled_list_physics_prevents_the_drag_from_resizing_the_sheet_until_rebuilt() {
    let controller = DraggableScrollableController::new();
    let scene = |physics| {
        with_direction(sheet(0.25, 1., 0.25, false, physics).with_controller(controller.clone()))
    };
    let mut runtime =
        Runtime::new(scene(Some(ScrollPhysics::clamping().never_scrollable()))).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start);
    let position = Offset::new(20., bounds(&runtime, Key::Value(FIRST_ROW)).origin.y + 12.5);
    drag(
        &mut runtime,
        start + Duration::from_millis(10),
        position,
        -300.,
    );
    assert_eq!(controller.pixels(), Some(150.));
    assert_eq!(bounds(&runtime, LIST), expected(450., 150.));

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(None)).unwrap();
    frame(&mut runtime, start + Duration::from_secs(2));
    drag(
        &mut runtime,
        start + Duration::from_millis(2_010),
        position,
        -300.,
    );
    assert_eq!(controller.pixels(), Some(450.));
    assert_eq!(bounds(&runtime, LIST), expected(150., 450.));
}

#[test]
fn a_controller_cannot_be_stolen_by_a_second_live_sheet() {
    let controller = DraggableScrollableController::new();
    let child = |initial| -> Widget {
        DraggableScrollableSheet::new(|_| Widget::box_(Size::new(50., 50.), Color::WHITE))
            .extents(0.25, 1., initial)
            .with_controller(controller.clone())
            .into()
    };
    let mut runtime = Runtime::new(with_direction(Stack::new([child(0.5), child(0.7)]))).unwrap();
    let error = runtime
        .run_frame_at(Constraints::tight(VIEW), Instant::now())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("cannot attach to multiple sheets"),
        "{error}"
    );
    assert_eq!(
        controller.size(),
        Some(0.5),
        "the first live sheet still owns it"
    );
}

#[test]
fn a_replacement_can_reuse_the_controller_after_the_prior_sheet_is_unmounted() {
    let controller = DraggableScrollableController::new();
    let scene = |key| {
        with_direction(
            Widget::from(sheet(0.25, 1., 0.5, false, None).with_controller(controller.clone()))
                .with_key(Key::Value(key)),
        )
    };
    let mut runtime = Runtime::new(scene(1031)).unwrap();
    let start = Instant::now();
    frame(&mut runtime, start);
    assert_eq!(controller.size(), Some(0.5));

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, scene(1032)).unwrap();
    frame(&mut runtime, start + Duration::from_millis(16));
    assert!(runtime.tree().element_with_key(&Key::Value(1031)).is_none());
    assert!(runtime.tree().element_with_key(&Key::Value(1032)).is_some());
    assert!(controller.jump_to(0.6));
    frame(&mut runtime, start + Duration::from_millis(32));
    assert!((bounds(&runtime, LIST).size.height - 360.).abs() < 0.001);
}

#[test]
fn controller_reports_fractions_and_pixels_through_animation_and_drag() {
    use incular_animation::Curves;

    let sheet = sheet(0.25, 1., 0.5, false, None);
    let controller = sheet.controller();
    assert_eq!(controller.size_to_pixels(0.25), None);
    assert_eq!(controller.pixels_to_size(150.), None);
    let mut runtime = Runtime::new(with_direction(sheet)).unwrap();
    let t = Instant::now();
    frame(&mut runtime, t);

    assert_eq!(controller.size_to_pixels(0.25), Some(150.));
    assert_eq!(controller.pixels_to_size(150.), Some(0.25));
    let mut animation = controller
        .animate_to_with_curve(0.6, Duration::from_millis(200), Curves::LINEAR)
        .unwrap();
    animation.tick(Duration::from_millis(200));
    frame(&mut runtime, t + Duration::from_millis(200));
    assert!((bounds(&runtime, LIST).size.height - 360.).abs() < 0.001);
    assert_eq!(controller.size(), Some(0.6));
    assert!((controller.pixels().unwrap() - 360.).abs() < 0.001);

    let row = bounds(&runtime, Key::Value(FIRST_ROW + 5));
    drag(
        &mut runtime,
        t + Duration::from_millis(210),
        Offset::new(20., row.origin.y + 12.5),
        120.,
    );
    assert!((controller.size().unwrap() - 0.4).abs() < 0.00001);
    assert!((controller.pixels().unwrap() - 240.).abs() < 0.001);
    assert!((bounds(&runtime, LIST).size.height - 240.).abs() < 0.001);
}

#[test]
fn programmatic_motion_stays_current_across_a_retained_rebuild_until_reset() {
    use incular_animation::Curves;

    let controller = DraggableScrollableController::new();
    let scene = |initial| {
        with_direction(sheet(0.25, 1., initial, false, None).with_controller(controller.clone()))
    };
    let mut runtime = Runtime::new(scene(0.5)).unwrap();
    let t = Instant::now();
    frame(&mut runtime, t);
    let root = runtime.tree().root().unwrap();
    let assert_height = |runtime: &Runtime, height: f32| {
        let actual = bounds(runtime, LIST).size.height;
        assert!((actual - height).abs() < 0.001, "{actual} != {height}");
    };

    assert!(controller.jump_to(0.6));
    frame(&mut runtime, t + Duration::from_millis(16));
    assert_height(&runtime, 360.);
    runtime.schedule_update(root, scene(0.5)).unwrap();
    frame(&mut runtime, t + Duration::from_millis(32));
    assert_height(&runtime, 360.);

    assert!(controller.reset());
    frame(&mut runtime, t + Duration::from_millis(48));
    assert_height(&runtime, 300.);
    let duration = Duration::from_millis(200);
    let mut animation = controller
        .animate_to_with_curve(0.6, duration, Curves::LINEAR)
        .unwrap();
    animation.tick(duration);
    frame(&mut runtime, t + Duration::from_millis(248));
    assert_height(&runtime, 360.);
    runtime.schedule_update(root, scene(0.5)).unwrap();
    frame(&mut runtime, t + Duration::from_millis(264));
    assert_height(&runtime, 360.);

    // A change to the initial property matters on a pristine sheet, but
    // not after even a same-size explicit programmatic takeover.
    assert!(controller.reset());
    runtime.schedule_update(root, scene(0.7)).unwrap();
    frame(&mut runtime, t + Duration::from_millis(280));
    assert_height(&runtime, 420.);
    assert!(!controller.jump_to(0.7));
    runtime.schedule_update(root, scene(0.8)).unwrap();
    frame(&mut runtime, t + Duration::from_millis(296));
    assert_height(&runtime, 420.);
}

#[test]
fn a_sheet_animation_samples_the_explicit_curve_not_the_native_default() {
    use incular_animation::{Curve, Curves};

    let sheet = sheet(0.25, 1., 0.5, false, None);
    let controller = sheet.controller();
    let mut runtime = Runtime::new(with_direction(sheet)).unwrap();
    let t = Instant::now();
    frame(&mut runtime, t);
    let millis = Duration::from_millis;

    let mut linear = controller
        .animate_to_with_curve(0.6, millis(100), Curves::LINEAR)
        .unwrap();
    linear.tick(millis(50));
    frame(&mut runtime, t + millis(50));
    assert!((bounds(&runtime, LIST).size.height - 330.).abs() < 0.001);
    linear.tick(millis(50));
    frame(&mut runtime, t + millis(100));
    assert!((bounds(&runtime, LIST).size.height - 360.).abs() < 0.001);

    let mut interval = controller
        .animate_to_with_curve(0.7, millis(100), Curve::interval(0.5, 1., &Curves::LINEAR))
        .unwrap();
    for (delta, absolute, height) in [(50, 150, 360.), (25, 175, 390.), (25, 200, 420.)] {
        interval.tick(millis(delta));
        frame(&mut runtime, t + millis(absolute));
        assert!((bounds(&runtime, LIST).size.height - height).abs() < 0.001);
    }
}

#[test]
fn releasing_between_snap_points_reaches_both_implied_extent_limits() {
    use TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    for platform in [Android, Fuchsia, Ios, Linux, MacOs, Windows] {
        let sheet = sheet(0.25, 1., 0.5, false, None).snap([0.5], Duration::ZERO);
        let controller = sheet.controller();
        let widget = ScrollConfiguration::new(with_direction(sheet))
            .behavior(ScrollBehavior::new().platform(platform));
        let mut runtime = Runtime::new(widget.into()).unwrap();
        let t = Instant::now();
        frame(&mut runtime, t);
        let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
        drag(
            &mut runtime,
            t + Duration::from_millis(10),
            Offset::new(20., row.origin.y + 12.5),
            -240.,
        );
        assert_eq!(controller.size(), Some(1.), "{platform:?}");
        assert_eq!(bounds(&runtime, LIST), expected(0., 600.));

        let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
        drag(
            &mut runtime,
            t + Duration::from_millis(1_100),
            Offset::new(20., row.origin.y + 12.5),
            420.,
        );
        assert_eq!(controller.size(), Some(0.25), "{platform:?}");
        assert_eq!(bounds(&runtime, LIST), expected(450., 150.));
    }
}

#[test]
fn changing_sheet_parameters_updates_geometry_and_resnaps_after_user_motion() {
    use TargetPlatform::{Android, Fuchsia, Ios, Linux, MacOs, Windows};
    for platform in [Android, Fuchsia, Ios, Linux, MacOs, Windows] {
        let controller = DraggableScrollableController::new();
        let scene = |initial, maximum, snap| {
            let mut configured =
                sheet(0.25, maximum, initial, false, None).with_controller(controller.clone());
            if let Some(point) = snap {
                configured = configured.snap([point], Duration::ZERO);
            }
            ScrollConfiguration::new(with_direction(configured))
                .behavior(ScrollBehavior::new().platform(platform))
                .into()
        };
        let mut runtime = Runtime::new(scene(0.5, 1., None)).unwrap();
        let t = Instant::now();
        let ms = Duration::from_millis;
        frame(&mut runtime, t);
        let root = runtime.tree().root().unwrap();
        let check = |runtime: &Runtime, fraction: f32| {
            let height = fraction * VIEW.height;
            let actual = bounds(runtime, LIST);
            assert!(
                (actual.size.height - height).abs() < 0.001,
                "{platform:?}: {actual:?}, expected {fraction}"
            );
            assert!((actual.origin.y - (VIEW.height - height)).abs() < 0.001);
            assert!((controller.size().unwrap() - fraction).abs() < 0.00001);
        };
        check(&runtime, 0.5);
        runtime.schedule_update(root, scene(0.6, 1., None)).unwrap();
        frame(&mut runtime, t + ms(16));
        check(&runtime, 0.6);
        runtime
            .schedule_update(root, scene(0.6, 0.9, None))
            .unwrap();
        frame(&mut runtime, t + ms(32));
        check(&runtime, 0.6);

        let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
        drag(
            &mut runtime,
            t + ms(42),
            Offset::new(20., row.origin.y + 12.5),
            -360.,
        );
        check(&runtime, 0.9);
        runtime
            .schedule_update(root, scene(0.7, 0.8, None))
            .unwrap();
        frame(&mut runtime, t + ms(1_064));
        check(&runtime, 0.8);

        let row = bounds(&runtime, Key::Value(FIRST_ROW + 1));
        drag(
            &mut runtime,
            t + ms(1_074),
            Offset::new(20., row.origin.y + 12.5),
            120.,
        );
        check(&runtime, 0.6);
        runtime
            .schedule_update(root, scene(0.5, 0.8, Some(0.5)))
            .unwrap();
        for tick in [2_096, 2_112, 2_176, 2_400] {
            frame(&mut runtime, t + ms(tick));
        }
        check(&runtime, 0.5);

        runtime
            .schedule_update(root, scene(0.5, 0.8, Some(0.6)))
            .unwrap();
        for tick in [2_416, 2_432, 2_496, 2_720] {
            frame(&mut runtime, t + ms(tick));
        }
        check(&runtime, 0.6);
    }
}
