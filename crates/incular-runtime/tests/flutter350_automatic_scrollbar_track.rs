//! Automatic desktop scrollbar track timing against Flutter's RawScrollbar.

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{
    Directionality, ScrollBehavior, ScrollConfiguration, SingleChildScrollView, Widget,
};
use std::time::Duration;

struct Scene {
    runtime: Runtime,
    controller: ScrollController,
    origin: Instant,
}

impl Scene {
    fn init() -> Self {
        let controller = ScrollController::new();
        let view = SingleChildScrollView::new(Widget::box_(Size::new(4000., 4000.), Color::WHITE))
            .controller(controller.clone());
        let widget = ScrollConfiguration::new(view)
            .behavior(ScrollBehavior::new().platform(TargetPlatform::Linux));
        let runtime = Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap();
        let mut scene = Self {
            runtime,
            controller,
            origin: Instant::now(),
        };
        scene.frame(0);
        scene.controller.jump_to(20.);
        scene.frame(10);
        scene.frame(310);
        assert_eq!(scene.controller.offset(), 20.);
        scene
    }

    fn frame(&mut self, ms: u64) {
        self.runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                self.origin + Duration::from_millis(ms),
            )
            .unwrap();
    }

    fn touch(&mut self, ms: u64, phase: PointerPhase, x: f32) {
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                phase,
                position: Offset::new(x, 240.),
                kind: PointerDeviceKind::Touch,
                buttons: u32::from(matches!(phase, PointerPhase::Down | PointerPhase::Move)),
                button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                    .then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
            },
            self.origin + Duration::from_millis(ms),
        );
    }
}

#[test]
fn automatic_track_tap_animates_eighty_percent_of_the_viewport() {
    let mut scene = Scene::init();
    scene.touch(330, PointerPhase::Down, 797.);
    scene.frame(330);
    assert_eq!(scene.controller.offset(), 20.);
    scene.touch(330, PointerPhase::Up, 797.);
    scene.frame(330);
    assert_eq!(scene.controller.offset(), 20.);
    scene.frame(380);
    assert!((scene.controller.offset() - 260.).abs() < 0.01);
    scene.frame(430);
    assert_eq!(scene.controller.offset(), 500.);
}

#[test]
fn an_accepted_automatic_track_hold_pages_once() {
    let mut scene = Scene::init();
    scene.touch(330, PointerPhase::Down, 797.);
    scene.frame(330);
    assert_eq!(scene.controller.offset(), 20.);
    scene.frame(380);
    assert!((scene.controller.offset() - 260.).abs() < 0.01);
    scene.frame(430);
    assert_eq!(scene.controller.offset(), 500.);
    scene.touch(550, PointerPhase::Up, 797.);
    scene.frame(710);
    assert_eq!(scene.controller.offset(), 500.);
}

#[test]
fn automatic_track_motion_or_cancel_does_not_restart_an_accepted_page() {
    for move_away in [false, true] {
        let mut scene = Scene::init();
        scene.touch(330, PointerPhase::Down, 797.);
        scene.frame(330);
        if move_away {
            scene.touch(350, PointerPhase::Move, 750.);
            scene.touch(360, PointerPhase::Up, 750.);
        } else {
            scene.touch(350, PointerPhase::Cancel, 797.);
        }
        scene.frame(600);
        assert_eq!(scene.controller.offset(), 500.);
    }
}
