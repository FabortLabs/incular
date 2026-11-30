use std::time::{Duration, Instant};

use incular_config::{Constraints, RuntimeEnvironment, TargetPlatform, TextDirection};
use incular_core::{Offset, PointerDeviceKind, PointerPhase, Size};
use incular_gestures::PointerEvent;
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
        self.time_ms = stamp;
        if phase == PointerPhase::Down {
            self.pointer += 1;
        }
        self.tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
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
