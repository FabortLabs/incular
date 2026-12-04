//! Mounted, design-neutral Expansible against the Flutter 3.50.0 fixtures.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use incular_animation::{AnimationStyle, Curve};
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Directionality, Expansible, ExpansibleController, GestureDetector, PageStorage,
    PageStorageBucket, PageStorageKey, TickerMode, Widget, internal::Key,
};

const HEADER: Color = Color::rgba(213, 103, 41, 255);
const BODY: Color = Color::rgba(23, 137, 191, 255);
const BOUNDS: Size = Size {
    width: 800.,
    height: 600.,
};

fn header() -> Widget {
    Widget::box_(Size::new(80., 14.), HEADER).with_key(Key::Value(901))
}

fn body() -> Widget {
    Widget::box_(Size::new(80., 50.), BODY).with_key(Key::Value(902))
}

fn toggle_header(controller: &ExpansibleController) -> Widget {
    let controller = controller.clone();
    GestureDetector::new(header())
        .on_tap(move || controller.toggle())
        .into()
}

fn widget(child: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, child).into()
}

fn frame(runtime: &mut Runtime, at: Instant) -> DisplayList {
    runtime
        .run_frame_at(Constraints::tight(BOUNDS), at)
        .unwrap()
        .0
}

fn painted(display: &DisplayList, color: Color) -> bool {
    display.expanded().commands().iter().any(
        |command| matches!(command, PaintCommand::Rect { color: actual, .. } if *actual == color),
    )
}

fn body_bottom(runtime: &Runtime) -> f32 {
    let tree = runtime.tree();
    let key = tree.element_with_key(&Key::Value(902)).unwrap();
    let bounds = tree.element_bounds(key).unwrap();
    bounds.origin.y + bounds.size.height
}

fn tap(runtime: &mut Runtime, at: Instant) {
    let tree = runtime.tree();
    let id = tree.element_with_key(&Key::Value(901)).unwrap();
    let rect = tree.element_bounds(id).unwrap();
    let position = Offset::new(rect.origin.x + rect.size.width / 2., rect.origin.y + 4.);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input_at(InputEvent::Pointer { phase, position }, at);
    }
}

#[test]
fn real_header_taps_and_controller_methods_notify_only_on_changes() {
    let controller = ExpansibleController::new();
    let events = Rc::new(RefCell::new(Vec::new()));
    let subscription = controller.add_listener({
        let events = events.clone();
        let controller = controller.clone();
        move || events.borrow_mut().push(controller.is_expanded())
    });
    let mut runtime = Runtime::new(widget(
        Expansible::new(toggle_header(&controller), body()).controller(controller.clone()),
    ))
    .unwrap();
    let at = Instant::now();
    assert!(!painted(&frame(&mut runtime, at), BODY));

    tap(&mut runtime, at + Duration::from_millis(10));
    frame(&mut runtime, at + Duration::from_millis(10));
    assert!(painted(
        &frame(&mut runtime, at + Duration::from_millis(250)),
        BODY
    ));

    tap(&mut runtime, at + Duration::from_millis(300));
    frame(&mut runtime, at + Duration::from_millis(300));
    assert!(!painted(
        &frame(&mut runtime, at + Duration::from_millis(540)),
        BODY
    ));

    controller.expand();
    controller.expand();
    frame(&mut runtime, at + Duration::from_millis(600));
    assert!(painted(
        &frame(&mut runtime, at + Duration::from_millis(850)),
        BODY
    ));
    controller.collapse();
    controller.collapse();
    frame(&mut runtime, at + Duration::from_millis(900));
    assert!(!painted(
        &frame(&mut runtime, at + Duration::from_millis(1150)),
        BODY
    ));
    assert_eq!(*events.borrow(), [true, false, true, false]);

    drop(subscription);
    controller.toggle();
    assert_eq!(*events.borrow(), [true, false, true, false]);
    assert!(controller.is_expanded());
}

#[test]
fn initially_expanded_body_is_visible_without_waiting_for_a_ticker() {
    let controller = ExpansibleController::new();
    controller.expand();
    let mut runtime = Runtime::new(widget(
        Expansible::new(toggle_header(&controller), body()).controller(controller.clone()),
    ))
    .unwrap();
    let at = Instant::now();
    assert!(painted(&frame(&mut runtime, at), BODY));
    assert_eq!(body_bottom(&runtime), 64.);
    tap(&mut runtime, at + Duration::from_millis(10));
    frame(&mut runtime, at + Duration::from_millis(10));
    assert!(!painted(
        &frame(&mut runtime, at + Duration::from_millis(250)),
        BODY
    ));
}

#[test]
fn custom_composition_can_omit_the_body_entirely() {
    let controller = ExpansibleController::new();
    let body_builds = Rc::new(Cell::new(0));
    let mut runtime = Runtime::new(widget(
        Expansible::with_builders(
            {
                let controller = controller.clone();
                move |_, _| toggle_header(&controller)
            },
            {
                let body_builds = body_builds.clone();
                move |_, _| {
                    body_builds.set(body_builds.get() + 1);
                    body()
                }
            },
        )
        .controller(controller.clone())
        .expansible_builder(|_, header, _, _| header),
    ))
    .unwrap();
    let at = Instant::now();
    for expanded in [false, true, false, true, false] {
        if controller.is_expanded() != expanded {
            controller.toggle();
        }
        let display = frame(&mut runtime, at);
        assert!(painted(&display, HEADER));
        assert!(!painted(&display, BODY));
        assert!(runtime.tree().element_with_key(&Key::Value(902)).is_none());
    }
    assert!(body_builds.get() > 0);
}

#[test]
fn collapsed_bodies_are_offstage_by_default_or_unmounted_on_request() {
    for maintain in [true, false] {
        let controller = ExpansibleController::new();
        let enabled = Rc::new(Cell::new(None));
        let panel = Expansible::new(
            header(),
            Builder::new({
                let enabled = enabled.clone();
                move |context| {
                    enabled.set(Some(TickerMode::of(context)));
                    body()
                }
            }),
        )
        .controller(controller.clone())
        .maintain_state(maintain);
        let mut runtime = Runtime::new(widget(panel)).unwrap();
        let at = Instant::now();
        assert!(!painted(&frame(&mut runtime, at), BODY));
        let id = |runtime: &Runtime| runtime.tree().element_with_key(&Key::Value(902));
        let original = id(&runtime);
        assert_eq!(original.is_some(), maintain);
        assert_eq!(enabled.get(), maintain.then_some(false));

        controller.expand();
        frame(&mut runtime, at + Duration::from_millis(10));
        assert!(painted(
            &frame(&mut runtime, at + Duration::from_millis(250)),
            BODY
        ));
        let open = id(&runtime).unwrap();
        assert_eq!(enabled.get(), Some(true));
        if maintain {
            assert_eq!(original, Some(open));
        }
        controller.collapse();
        frame(&mut runtime, at + Duration::from_millis(300));
        assert!(painted(
            &frame(&mut runtime, at + Duration::from_millis(350)),
            BODY
        ));
        assert!(!painted(
            &frame(&mut runtime, at + Duration::from_millis(540)),
            BODY
        ));
        if maintain {
            assert_eq!(id(&runtime), Some(open));
            assert_eq!(enabled.get(), Some(false));
        } else {
            assert_eq!(id(&runtime), None);
        }
    }
}

#[test]
fn a_new_controller_takes_over_without_remounting_the_header() {
    let old = ExpansibleController::new();
    let new = ExpansibleController::new();
    let panel = |controller| widget(Expansible::new(header(), body()).controller(controller));
    let mut runtime = Runtime::new(panel(old.clone())).unwrap();
    let at = Instant::now();
    assert!(!painted(&frame(&mut runtime, at), BODY));
    let header_id = runtime.tree().element_with_key(&Key::Value(901)).unwrap();
    {
        let root = runtime.tree().root().unwrap();
        runtime.schedule_update(root, panel(new.clone())).unwrap();
        assert!(!painted(
            &frame(&mut runtime, at + Duration::from_millis(10)),
            BODY
        ));
    }
    new.expand();
    frame(&mut runtime, at + Duration::from_millis(20));
    assert!(painted(
        &frame(&mut runtime, at + Duration::from_millis(250)),
        BODY
    ));
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, panel(old.clone())).unwrap();
    frame(&mut runtime, at + Duration::from_millis(300));
    assert!(!painted(
        &frame(&mut runtime, at + Duration::from_millis(550)),
        BODY
    ));
    assert_eq!(
        runtime.tree().element_with_key(&Key::Value(901)),
        Some(header_id)
    );
    new.collapse();
    new.expand();
    assert!(!painted(
        &frame(&mut runtime, at + Duration::from_millis(800)),
        BODY
    ));
    old.expand();
    frame(&mut runtime, at + Duration::from_millis(850));
    assert!(painted(
        &frame(&mut runtime, at + Duration::from_millis(1100)),
        BODY
    ));
}

#[test]
fn legacy_and_style_animation_curves_match_pinned_halfway_geometry() {
    for style in [false, true] {
        let controller = ExpansibleController::new();
        let panel = Expansible::new(toggle_header(&controller), body()).controller(controller);
        let panel = if style {
            panel.animation_style(
                AnimationStyle::new()
                    .duration(Duration::from_millis(120))
                    .curve(Curve::EaseOut)
                    .reverse_curve(Curve::EaseIn),
            )
        } else {
            panel
                .duration(Duration::from_millis(120))
                .curve(Curve::EaseOut)
                .reverse_curve(Curve::EaseIn)
        };
        let mut runtime = Runtime::new(widget(panel)).unwrap();
        let at = Instant::now();
        let time = |ms| at + Duration::from_millis(ms);
        assert!(!painted(&frame(&mut runtime, time(0)), BODY));
        tap(&mut runtime, time(10));
        frame(&mut runtime, time(10));
        frame(&mut runtime, time(70));
        assert_eq!(body_bottom(&runtime), 56.089_844_f32);
        frame(&mut runtime, time(131));
        assert_eq!(body_bottom(&runtime), 64.);
        frame(&mut runtime, time(200));
        assert_eq!(body_bottom(&runtime), 64.);
        tap(&mut runtime, time(210));
        frame(&mut runtime, time(210));
        frame(&mut runtime, time(270));
        assert_eq!(body_bottom(&runtime), 46.910_156_f32);
        assert!(!painted(&frame(&mut runtime, time(331)), BODY));
    }
}

#[test]
fn animation_style_overrides_legacy_clock_and_can_disable_animation() {
    let controller = ExpansibleController::new();
    let panel = |style| {
        widget(
            Expansible::new(header(), body())
                .controller(controller.clone())
                .duration(Duration::from_secs(2))
                .curve(Curve::Ease)
                .animation_style(style),
        )
    };
    let mut runtime = Runtime::new(panel(
        AnimationStyle::new()
            .duration(Duration::from_millis(100))
            .curve(Curve::Linear),
    ))
    .unwrap();
    let at = Instant::now();
    let ms = |value| at + Duration::from_millis(value);
    frame(&mut runtime, ms(0));
    controller.expand();
    frame(&mut runtime, ms(10));
    frame(&mut runtime, ms(60));
    assert_eq!(body_bottom(&runtime), 51.5);
    frame(&mut runtime, ms(111));
    assert_eq!(body_bottom(&runtime), 64.);

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, panel(AnimationStyle::NO_ANIMATION))
        .unwrap();
    frame(&mut runtime, ms(130));
    controller.collapse();
    assert!(!painted(&frame(&mut runtime, ms(150)), BODY));
    controller.expand();
    assert!(painted(&frame(&mut runtime, ms(160)), BODY));
    assert_eq!(body_bottom(&runtime), 64.);
}

#[test]
fn zero_area_can_expand_and_collapse() {
    let controller = ExpansibleController::new();
    let panel = Widget::from(Expansible::new(header(), body()).controller(controller.clone()))
        .with_key(Key::Value(903));
    let mut runtime = Runtime::new(widget(panel)).unwrap();
    let at = Instant::now();
    for (ms, expanded) in [
        (0, false),
        (20, true),
        (100, true),
        (260, false),
        (500, false),
    ] {
        if controller.is_expanded() != expanded {
            controller.toggle();
        }
        runtime
            .run_frame_at(
                Constraints::tight(Size::ZERO),
                at + Duration::from_millis(ms),
            )
            .unwrap();
        let tree = runtime.tree();
        let id = tree.element_with_key(&Key::Value(903)).unwrap();
        assert_eq!(tree.element_bounds(id).unwrap().size, Size::ZERO);
    }
}

#[test]
fn a_page_storage_key_restores_the_last_controller_state() {
    let storage = PageStorageBucket::default();
    let key = PageStorageKey::new("expansible settings");
    let controller = ExpansibleController::new();
    let mount = |controller: ExpansibleController| {
        widget(PageStorage::with_bucket(
            storage.clone(),
            Expansible::new(header(), body())
                .controller(controller)
                .page_storage_key(key.clone())
                .animation_style(AnimationStyle::NO_ANIMATION),
        ))
    };
    let at = Instant::now();
    let mut first = Runtime::new(mount(controller.clone())).unwrap();
    assert!(!painted(&frame(&mut first, at), BODY));
    controller.toggle();
    assert!(painted(
        &frame(&mut first, at + Duration::from_millis(1)),
        BODY
    ));
    assert_eq!(storage.read_state(&key).unwrap().as_bool(), Some(true));
    drop(first);
    let replacement = ExpansibleController::new();
    let mut second = Runtime::new(mount(replacement.clone())).unwrap();
    assert!(painted(
        &frame(&mut second, at + Duration::from_millis(2)),
        BODY
    ));
    assert!(replacement.is_expanded());
}

#[test]
fn header_builders_find_the_nearest_controller_and_discarded_bodies_are_not_mounted() {
    let controller = ExpansibleController::new();
    let observed = Rc::new(RefCell::new(None));
    let body_builds = Rc::new(Cell::new(0));
    let panel = Expansible::with_builders(
        {
            let observed = observed.clone();
            move |context, _| {
                observed.replace(ExpansibleController::maybe_of(context));
                header()
            }
        },
        {
            let body_builds = body_builds.clone();
            move |_, _| {
                body_builds.set(body_builds.get() + 1);
                body()
            }
        },
    )
    .controller(controller.clone())
    .maintain_state(false)
    .animation_style(AnimationStyle::NO_ANIMATION);
    let mut runtime = Runtime::new(widget(panel)).unwrap();
    let time = Instant::now();
    frame(&mut runtime, time);
    assert_eq!(*observed.borrow(), Some(controller.clone()));
    assert!(body_builds.get() > 0);
    assert!(runtime.tree().element_with_key(&Key::Value(902)).is_none());
    observed.borrow().as_ref().unwrap().toggle();
    assert!(painted(
        &frame(&mut runtime, time + Duration::from_millis(1)),
        BODY
    ));
}
