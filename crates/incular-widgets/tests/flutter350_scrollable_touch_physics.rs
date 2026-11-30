use std::time::{Duration, Instant};

use incular_config::{Constraints, RuntimeEnvironment, TargetPlatform, TextDirection};
use incular_core::{Offset, PointerDeviceKind, PointerPhase, Size};
use incular_gestures::PointerEvent;
use incular_scroll::ScrollPhysics;
use incular_widgets::{
    CustomScrollView, Directionality, ScrollBehavior, ScrollConfiguration, ScrollController,
    SizedBox, Sliver, SliverToBoxAdapter, internal::WidgetTree,
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

struct ScrollRig {
    tree: WidgetTree,
    controller: ScrollController,
    base: Instant,
    time_ms: u64,
    pointer: u64,
}

impl ScrollRig {
    fn new(platform: TargetPlatform) -> Self {
        let controller = ScrollController::new();
        let content =
            Box::new(SliverToBoxAdapter::new(SizedBox::new().height(2000.))) as Box<dyn Sliver>;
        let scroll = CustomScrollView::new([content]).controller(controller.clone());
        let view = Directionality::new(
            TextDirection::Ltr,
            ScrollConfiguration::new(scroll)
                .behavior(ScrollBehavior::new().platform(platform).scrollbars(false)),
        );
        let mut tree = WidgetTree::new();
        tree.set_environment(RuntimeEnvironment {
            viewport: WINDOW,
            scale_factor: 3.,
            ..Default::default()
        });
        tree.mount(view.into()).unwrap();
        tree.layout(Constraints::tight(WINDOW)).unwrap();
        Self {
            tree,
            controller,
            base: Instant::now(),
            time_ms: 0,
            pointer: 0,
        }
    }

    fn touch(&mut self, phase: PointerPhase, y: f32, stamp: u64) {
        self.pointer_event(PointerDeviceKind::Touch, phase, y, stamp);
    }

    fn pointer_event(&mut self, kind: PointerDeviceKind, phase: PointerPhase, y: f32, stamp: u64) {
        self.time_ms = stamp;
        if phase == PointerPhase::Down {
            self.pointer += 1;
        }
        self.tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            kind,
            PointerEvent {
                pointer: self.pointer,
                phase,
                position: Offset::new(400., y),
                time: self.base + Duration::from_millis(stamp),
            },
        );
    }

    fn trace(&mut self, steps: &[(f32, u64, f32)]) {
        let mut y = 300.;
        self.touch(PointerPhase::Down, y, 0);
        for &(delta, at, expected) in steps {
            y += delta;
            self.touch(PointerPhase::Move, y, at);
            let position = self.controller.offset();
            assert!(
                (position - expected).abs() < 0.00001,
                "delta={delta}, at={at}: {position} != {expected}"
            );
        }
        self.touch(PointerPhase::Cancel, y, self.time_ms);
    }
}

#[test]
fn small_android_touch_drags_never_get_absorbed_by_the_start_threshold() {
    ScrollRig::new(TargetPlatform::Android).trace(&[
        (-0.5, 0, 0.5),
        (-0.5, 10, 1.),
        (-0.5, 20, 1.5),
    ]);
}

#[test]
fn apple_touch_threshold_is_strict_and_preserves_a_deliberate_break() {
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        ScrollRig::new(platform).trace(&[
            (-0.5, 0, 0.),
            (-0.5, 10, 0.),
            (-0.5, 20, 0.),
            (-1., 30, 0.),
            (-1., 40, 0.),
            (-0.5, 50, 0.5),
        ]);
        ScrollRig::new(platform).trace(&[(-30., 0, 30.)]);
    }
}

#[test]
fn apple_threshold_eases_a_hesitant_start_without_attenuating_continuing_steps() {
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        ScrollRig::new(platform).trace(&[(-10., 0, 3.5 / 3.), (-10., 20, 10. + 3.5 / 3.)]);
        ScrollRig::new(platform).trace(&[
            (-30., 0, 30.),
            (-0.5, 20, 30.5),
            (-0.5, 40, 31.),
            (-0.5, 60, 31.5),
        ]);
    }
}

#[test]
fn a_real_stationary_sample_rearms_the_apple_threshold_without_ending_the_drag() {
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        ScrollRig::new(platform).trace(&[
            (-30., 0, 30.),
            (-0.5, 20, 30.5),
            (0., 21, 30.5),
            (0., 120, 30.5),
            (-1., 140, 30.5),
            (-1., 150, 30.5),
            (-1., 160, 30.5),
            (-1., 170, 31.5),
            (-1., 180, 32.5),
        ]);
    }
}

impl ScrollRig {
    fn pump(&mut self, elapsed_ms: u64) -> bool {
        self.time_ms += elapsed_ms;
        let now = self.base + Duration::from_millis(self.time_ms);
        let active = self.tree.pump_scroll_flings(now, false);
        self.tree.update_compositor(now).unwrap();
        self.tree.layout(Constraints::tight(WINDOW)).unwrap();
        active
    }

    fn fling(&mut self, dy: f32, speed: f32) -> f32 {
        let step_ms = (1000. * dy.abs() / (50. * speed)).round() as u64;
        let start = self.time_ms;
        self.touch(PointerPhase::Down, 300., start);
        let mut frame = 0;
        for i in 0..=50 {
            let y = 300. + dy * (i as f32 / 50.);
            let elapsed = i * step_ms;
            self.touch(PointerPhase::Move, y, start + elapsed);
            if elapsed - frame >= 16 {
                self.pump(0);
                frame = elapsed;
            }
        }
        self.touch(PointerPhase::Up, 300. + dy, start + 51 * step_ms);
        assert!(
            self.pump(0),
            "fling with dy {dy} and speed {speed} did not start"
        );
        self.controller.activity_velocity()
    }
}

#[test]
fn repeated_flings_build_momentum_on_apple_and_not_on_android() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::MacOs,
    ] {
        let mut scene = ScrollRig::new(platform);
        let first = scene.fling(-200., 1000.);
        assert!((first - 1000.).abs() < 0.01, "{platform:?}: first {first}");
        scene.pump(10);
        let repeated = scene.fling(-200., 1000.);
        if platform.is_apple() {
            assert!(repeated > 1100., "{platform:?}: {repeated}");
        } else {
            assert!((repeated - 1000.).abs() < 0.01, "{platform:?}: {repeated}");
        }
    }
}

#[test]
fn a_slow_release_or_opposite_fling_does_not_get_carried_apple_momentum() {
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        let mut scene = ScrollRig::new(platform);
        scene.fling(-200., 1000.);
        scene.pump(10);
        assert!(scene.fling(-200., 1000.) > 1100.);
        scene.pump(10);
        let _ = scene.fling(-200., 200.);
        scene.pump(10);
        let slow = scene.controller.activity_velocity();
        assert!(
            (0. ..200.).contains(&slow),
            "{platform:?}: slow sample {slow}"
        );

        let mut scene = ScrollRig::new(platform);
        scene.fling(-200., 1000.);
        scene.pump(10);
        let opposite = scene.fling(200., 1000.);
        assert!(
            (opposite + 1000.).abs() < 0.01,
            "{platform:?}: opposite {opposite}"
        );
    }
}

#[test]
fn holding_a_running_fling_discards_momentum_and_a_held_rebound_can_restart() {
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        let mut scene = ScrollRig::new(platform);
        scene.fling(-200., 1000.);
        scene.pump(10);
        assert!(scene.controller.activity_velocity() > 0.);
        let held_from = scene.controller.offset();
        scene.touch(PointerPhase::Down, 300., scene.time_ms);
        assert!(!scene.pump(40));
        scene.touch(PointerPhase::Up, 300., scene.time_ms);
        assert_eq!(scene.controller.activity_velocity(), 0.);
        assert_eq!(scene.controller.offset(), held_from);

        let mut scene = ScrollRig::new(platform);
        scene.touch(PointerPhase::Down, 300., 0);
        scene.touch(PointerPhase::Move, 500., 0);
        scene.touch(PointerPhase::Up, 500., 0);
        assert_eq!(scene.controller.offset(), -200.);
        assert!(scene.pump(0));
        assert!(scene.pump(10));
        let held = scene.controller.offset();
        assert!((-200. ..0.).contains(&held));
        scene.touch(PointerPhase::Down, 300., scene.time_ms);
        assert!(!scene.pump(100));
        assert_eq!(scene.controller.offset(), held);
        scene.touch(PointerPhase::Up, 300., scene.time_ms);
        assert!(
            scene.pump(60_000),
            "a release without dragging must restart the rebound"
        );
        assert!(!scene.pump(60_000));
        assert_eq!(scene.controller.offset(), 0.);
    }
}

fn interactive_scene(
    controller: &ScrollController,
    physics: ScrollPhysics,
) -> incular_widgets::Widget {
    use incular_core::Color;
    use incular_widgets::{GestureDetector, Widget};
    let child =
        Widget::box_(Size::new(800., 2000.), Color::WHITE).with_key("interactive scroll child");
    let child = GestureDetector::new(child).on_tap(|| {});
    let content = Box::new(SliverToBoxAdapter::new(child)) as Box<dyn Sliver>;
    let scroll = CustomScrollView::new([content])
        .controller(controller.clone())
        .physics(physics);
    Directionality::new(TextDirection::Ltr, scroll).into()
}

impl ScrollRig {
    fn interactive() -> Self {
        Self::interactive_with_physics(ScrollPhysics::ALWAYS_SCROLLABLE)
    }

    fn interactive_with_physics(physics: ScrollPhysics) -> Self {
        let mut rig = Self::new(TargetPlatform::Android);
        let root = rig.tree.root().unwrap();
        rig.tree
            .update(root, interactive_scene(&rig.controller, physics))
            .unwrap();
        rig.pump(0);
        rig
    }

    fn hits_content(&self) -> bool {
        let child = self
            .tree
            .element_with_key(&"interactive scroll child".into())
            .unwrap();
        self.tree.hit_test(Offset::new(400., 300.)) == self.tree.render_id(child)
    }

    fn disable_drag(&mut self) {
        let root = self.tree.root().unwrap();
        self.tree
            .update(
                root,
                interactive_scene(&self.controller, ScrollPhysics::NEVER_SCROLLABLE),
            )
            .unwrap();
        self.pump(0);
    }
}

#[test]
fn a_hold_keeps_scroll_content_interactive_even_when_drag_becomes_disabled() {
    let mut rig = ScrollRig::interactive();
    assert!(rig.hits_content());
    rig.touch(PointerPhase::Down, 300., 0);
    assert!(rig.hits_content());
    rig.disable_drag();
    assert!(rig.hits_content());
    rig.touch(PointerPhase::Up, 300., 200);
    assert!(rig.hits_content());
}

#[test]
fn a_recognized_drag_blocks_child_hits_until_drag_is_disabled() {
    let mut rig = ScrollRig::interactive();
    assert!(rig.hits_content());
    rig.touch(PointerPhase::Down, 300., 0);
    assert!(rig.hits_content());
    rig.touch(PointerPhase::Move, 200., 100);
    assert!(
        !rig.hits_content(),
        "an accepted touch drag ignores new child hits"
    );
    rig.disable_drag();
    assert!(rig.hits_content());
    let disabled_at = rig.controller.offset();
    rig.touch(PointerPhase::Move, 100., 200);
    assert_eq!(
        rig.controller.offset(),
        disabled_at,
        "the canceled contact cannot keep scrolling"
    );
    rig.touch(PointerPhase::Up, 100., 300);
    assert!(rig.hits_content());
}

#[test]
fn a_ballistic_cannot_hit_children_until_it_stops() {
    let mut rig = ScrollRig::interactive();
    assert!(rig.hits_content());
    rig.fling(-100., 1000.);
    assert!(!rig.hits_content());
    for tick in 1..=120 {
        if !rig.pump(16) {
            break;
        }
        assert_ne!(tick, 120, "fling did not settle");
    }
    assert!(!rig.controller.is_scrolling());
    assert!(rig.hits_content());
}

#[test]
fn pointer_inertia_cancel_pins_the_exact_midfling_coordinate() {
    let mut rig = ScrollRig::new(TargetPlatform::Android);
    rig.fling(-200., 1000.);
    assert_eq!(rig.controller.offset(), 200.);
    assert!(rig.pump(200));
    let cursor = Offset::new(400., 300.);
    assert!(rig.tree.cancel_pointer_scroll_inertia_at(cursor));
    assert!(!rig.pump(0));
    let held = rig.controller.offset();
    assert!((held - 344.064_2).abs() <= 0.0001, "{held}");
    assert!(!rig.pump(4800));
    assert_eq!(rig.controller.offset(), held);
}

#[test]
fn held_drag_and_pointer_scroll_report_the_same_non_idle_direction() {
    use std::{cell::Cell, rc::Rc};

    let mut rig = ScrollRig::new(TargetPlatform::Fuchsia);
    let last = Rc::new(Cell::new(0));
    let _observe = rig.controller.add_position_listener({
        let last = last.clone();
        let controller = rig.controller.clone();
        move || {
            let direction = controller.user_scroll_direction_sign();
            if direction != 0 {
                last.set(direction);
            }
        }
    });
    for (index, (motion, wheel, expected)) in
        [(-20., 20., 1), (20., -20., -1)].into_iter().enumerate()
    {
        let now = 1000 * index as u64;
        rig.touch(PointerPhase::Down, 300., now);
        rig.touch(PointerPhase::Move, 300. + motion, now + 100);
        assert_eq!(last.get(), expected);
        rig.touch(PointerPhase::Up, 300. + motion, now + 800);
        assert_eq!(last.get(), expected);
        last.set(0);
        assert!(
            rig.tree
                .scroll_at(Offset::new(400., 300.), Offset::new(0., wheel))
        );
        assert_eq!(last.get(), expected);
    }
    assert_eq!(rig.controller.offset(), 0.);
}

#[test]
fn a_touch_drag_releases_child_hits_after_leaving_the_scroll_range() {
    let mut rig = ScrollRig::interactive_with_physics(ScrollPhysics::BOUNCING);
    rig.touch(PointerPhase::Down, 300., 0);
    rig.touch(PointerPhase::Move, 200., 75);
    rig.touch(PointerPhase::Move, 170., 100);
    assert!(!rig.controller.metrics().out_of_range());
    assert!(!rig.hits_content());

    rig.touch(PointerPhase::Move, 250., 175);
    rig.pump(0);
    assert!(rig.controller.metrics().out_of_range());
    assert!(rig.hits_content());

    rig.touch(PointerPhase::Move, 10., 250);
    rig.pump(0);
    assert!(!rig.controller.metrics().out_of_range());
    assert!(
        rig.hits_content(),
        "a drag that already released the hit gate must not reactivate it"
    );
    rig.touch(PointerPhase::Cancel, 10., 300);
}

fn scoped_custom_view(
    controller: &ScrollController,
    behavior: ScrollBehavior,
) -> incular_widgets::Widget {
    let child = Box::new(SliverToBoxAdapter::new(SizedBox::new().height(2000.))) as Box<dyn Sliver>;
    let scroll = CustomScrollView::new([child]).controller(controller.clone());
    Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(scroll).behavior(behavior),
    )
    .into()
}

#[test]
fn unknown_and_opted_in_mouse_drags_work_across_apple_and_android() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Ios,
        TargetPlatform::MacOs,
    ] {
        for (kind, configure_mouse, expected) in [
            (PointerDeviceKind::Unknown, false, 200.),
            (PointerDeviceKind::Mouse, false, 0.),
            (PointerDeviceKind::Mouse, true, 200.),
        ] {
            let mut rig = ScrollRig::new(platform);
            if configure_mouse {
                let root = rig.tree.root().unwrap();
                let behavior = ScrollBehavior::new()
                    .platform(platform)
                    .scrollbars(false)
                    .drag_devices([PointerDeviceKind::Mouse]);
                rig.tree
                    .update(root, scoped_custom_view(&rig.controller, behavior))
                    .unwrap();
                rig.pump(0);
            }
            assert_eq!(rig.controller.offset(), 0.);
            rig.pointer_event(kind, PointerPhase::Down, 300., 0);
            rig.pointer_event(kind, PointerPhase::Move, 100., 100);
            rig.pump(0);
            assert_eq!(
                rig.controller.offset(),
                expected,
                "{platform:?}, {kind:?}, mouse configured={configure_mouse}"
            );
            rig.pointer_event(kind, PointerPhase::Move, 300., 200);
            rig.pump(0);
            assert_eq!(rig.controller.offset(), 0.);
            rig.pointer_event(kind, PointerPhase::Cancel, 300., 300);
        }
    }
}

#[test]
fn replacing_inherited_device_policy_switches_from_mouse_to_stylus_without_resetting_scroll() {
    use incular_widgets::{ListView, Text, Widget};
    let mut rig = ScrollRig::new(TargetPlatform::Android);
    let root = rig.tree.root().unwrap();
    let list = Widget::from(
        ListView::builder(1000, |index| Text::new(format!("Item {index}")))
            .controller(rig.controller.clone()),
    );
    let frame = |kind| {
        let behavior = ScrollBehavior::new()
            .platform(TargetPlatform::Android)
            .scrollbars(false)
            .drag_devices([kind]);
        Directionality::new(
            TextDirection::Ltr,
            ScrollConfiguration::new(list.clone()).behavior(behavior),
        )
        .into()
    };
    rig.tree
        .update(root, frame(PointerDeviceKind::Mouse))
        .unwrap();
    rig.pump(0);
    let lease = rig.controller.attachment_id().unwrap();
    for (index, (kind, expected)) in [
        (PointerDeviceKind::Mouse, 100.),
        (PointerDeviceKind::Mouse, 100.),
        (PointerDeviceKind::Stylus, 200.),
    ]
    .into_iter()
    .enumerate()
    {
        if index == 1 {
            rig.tree
                .update(root, frame(PointerDeviceKind::Stylus))
                .unwrap();
            rig.pump(0);
            assert_eq!(rig.controller.attachment_id(), Some(lease));
        }
        let now = 1000 * index as u64;
        rig.pointer_event(kind, PointerPhase::Down, 300., now);
        rig.pointer_event(kind, PointerPhase::Move, 200., now + 100);
        rig.pointer_event(kind, PointerPhase::Up, 200., now + 800);
        assert!(!rig.pump(0));
        assert_eq!(rig.controller.offset(), expected, "{kind:?} at #{index}");
    }
}

#[test]
fn updating_scrollable_local_devices_keeps_its_implicit_position_and_changes_new_pointer_acceptance()
 {
    use incular_widgets::{Scrollable, Viewport, Widget};
    use std::{cell::RefCell, rc::Rc};

    for initially_set in [false, true] {
        let observed = Rc::new(RefCell::new(None::<ScrollController>));
        let scene = |behavior: Option<ScrollBehavior>| -> Widget {
            let observed = observed.clone();
            let mut scroll = Scrollable::new(move |controller| {
                *observed.borrow_mut() = Some(controller.clone());
                let contents = Box::new(SliverToBoxAdapter::new(SizedBox::new().height(2000.)))
                    as Box<dyn Sliver>;
                Viewport::new([contents]).controller(controller.clone())
            });
            if let Some(behavior) = behavior {
                scroll = scroll.scroll_behavior(behavior);
            }
            Directionality::new(TextDirection::Ltr, scroll).into()
        };
        let override_behavior = |allowed| {
            ScrollBehavior::new()
                .platform(TargetPlatform::Android)
                .scrollbars(false)
                .drag_devices(allowed)
        };
        let mut rig = ScrollRig::new(TargetPlatform::Android);
        let root = rig.tree.root().unwrap();
        rig.tree
            .update(
                root,
                scene(initially_set.then(|| override_behavior(Vec::new()))),
            )
            .unwrap();
        rig.pump(0);
        let owned = observed.borrow().clone().unwrap();
        let attachment = owned.attachment_id().unwrap();
        let kind = PointerDeviceKind::Mouse;

        rig.pointer_event(kind, PointerPhase::Down, 300., 0);
        rig.pointer_event(kind, PointerPhase::Move, 100., 100);
        assert_eq!(owned.offset(), 0.);
        if !initially_set {
            rig.pointer_event(kind, PointerPhase::Up, 100., 500);
        }
        rig.tree
            .update(root, scene(Some(override_behavior(vec![kind]))))
            .unwrap();
        rig.pump(0);
        assert_eq!(observed.borrow().as_ref(), Some(&owned));
        assert_eq!(owned.attachment_id(), Some(attachment));
        if initially_set {
            rig.pointer_event(kind, PointerPhase::Up, 100., 500);
        }
        rig.pointer_event(kind, PointerPhase::Down, 300., 600);
        rig.pointer_event(kind, PointerPhase::Move, 100., 700);
        assert_eq!(owned.offset(), 200.);
        rig.pointer_event(kind, PointerPhase::Up, 100., 1200);
        rig.pump(0);

        // An equivalent local rebuild while already scrolled does not reset
        // the retained implicit controller or its position.
        rig.tree
            .update(root, scene(Some(override_behavior(vec![kind]))))
            .unwrap();
        rig.pump(0);
        assert_eq!(observed.borrow().as_ref(), Some(&owned));
        assert_eq!(owned.attachment_id(), Some(attachment));
        assert_eq!(owned.offset(), 200.);
    }
}
