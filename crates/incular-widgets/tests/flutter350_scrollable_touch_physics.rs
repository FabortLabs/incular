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
