//! Flutter's absolute trackpad pan/zoom protocol on real scrolling viewports.

use std::time::{Duration, Instant};

use incular_config::{Axis, Constraints, TargetPlatform, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPanZoomEvent, PointerPanZoomPhase, Size};
use incular_runtime::Runtime;
use incular_scroll::ScrollController;
use incular_widgets::{
    Directionality, ListView, RawScrollbar, ScrollBehavior, ScrollConfiguration,
    SingleChildScrollView, SizedBox, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const CENTER: Offset = Offset::new(400., 300.);
const DESKTOP: [TargetPlatform; 4] = [
    TargetPlatform::MacOs,
    TargetPlatform::Linux,
    TargetPlatform::Windows,
    TargetPlatform::Fuchsia,
];

struct Fixture {
    runtime: Runtime,
    then: Instant,
    now: Duration,
    pointer: u64,
}

impl Fixture {
    fn new(widget: Widget) -> Self {
        let mut fixture = Self {
            runtime: Runtime::new(widget).unwrap(),
            then: Instant::now(),
            now: Duration::ZERO,
            pointer: 0,
        };
        fixture.frame();
        fixture
    }

    fn frame(&mut self) {
        self.runtime
            .run_frame_at(Constraints::tight(VIEW), self.then + self.now)
            .unwrap();
    }

    fn sample(&mut self, place: Offset, phase: PointerPanZoomPhase) {
        let stamp = self.then + self.now;
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerPanZoom(PointerPanZoomEvent {
                pointer: self.pointer,
                device: 901,
                position: place,
                phase,
                time: stamp,
                synthesized: false,
            }),
            stamp,
        );
    }

    fn fling(&mut self, place: Offset, move_by: Offset) {
        // WidgetTester.trackpadFling: 50 intervals at 500 logical px/s,
        // absolute pan samples, and frames about every 16 ms.
        self.pointer += 1;
        let length = move_by.x.hypot(move_by.y);
        let tick = Duration::from_secs_f32(length / (50. * 500.));
        let mut last_frame = self.now;
        self.sample(place, PointerPanZoomPhase::Start);
        for i in 0..=50 {
            self.sample(
                place,
                PointerPanZoomPhase::Update {
                    pan: Offset::new(move_by.x * i as f32 / 50., move_by.y * i as f32 / 50.),
                    rotation: 0.,
                    scale: 1.,
                },
            );
            self.now += tick;
            if self.now - last_frame > Duration::from_millis(16) {
                self.frame();
                last_frame = self.now;
            }
        }
        self.sample(place, PointerPanZoomPhase::End);
        for _ in 0..360 {
            self.frame();
            self.now += Duration::from_millis(16);
            if !self.runtime.frame_requested() {
                return;
            }
        }
        panic!("trackpad scroll did not settle");
    }
}

fn configured(widget: impl Into<Widget>, platform: TargetPlatform) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        ScrollConfiguration::new(widget).behavior(ScrollBehavior::new().platform(platform)),
    )
    .into()
}

#[test]
fn center_trackpad_flings_drive_both_axes_with_the_reference_sign_and_velocity() {
    for platform in DESKTOP {
        let controller = ScrollController::new();
        let build = |axis| {
            let view =
                SingleChildScrollView::new(Widget::box_(Size::new(1600., 1200.), Color::WHITE))
                    .scroll_direction(axis)
                    .controller(controller.clone());
            configured(
                RawScrollbar::new(controller.clone()).with_child(view),
                platform,
            )
        };
        let mut fixture = Fixture::new(build(Axis::Vertical));
        let root = fixture.runtime.tree().root().unwrap();
        for (axis, maximum) in [(Axis::Vertical, 600.), (Axis::Horizontal, 800.)] {
            if axis == Axis::Horizontal {
                fixture.runtime.schedule_update(root, build(axis)).unwrap();
                fixture.frame();
            }
            assert_eq!(controller.offset(), 0.);
            assert_eq!(controller.max_offset(), maximum);
            fixture.fling(CENTER, axis.offset(-maximum, 0.));
            assert_eq!(controller.offset(), maximum, "{platform:?}/{axis:?}");
            fixture.fling(CENTER, axis.offset(maximum, 0.));
            assert_eq!(controller.offset(), 0., "{platform:?}/{axis:?}");

            fixture.fling(CENTER, axis.offset(-100., 0.));
            assert!(
                controller.offset() > 100.,
                "{platform:?}/{axis:?} at {}",
                controller.offset()
            );
            assert!(controller.jump_to(maximum));
            fixture.fling(CENTER, axis.offset(100., 0.));
            assert!(
                controller.offset() < maximum - 100.,
                "{platform:?}/{axis:?} at {}",
                controller.offset()
            );
            assert!(controller.jump_to(0.));
        }
    }
}

#[test]
fn trackpad_arena_selects_the_axis_of_nested_default_scrollbar_lists() {
    for platform in DESKTOP {
        let horizontal = ScrollController::new();
        let vertical = ScrollController::new();
        let nested =
            ListView::new((0..5).map(|_| Widget::box_(Size::new(200., 200.), Color::WHITE)))
                .scroll_direction(Axis::Horizontal)
                .controller(horizontal.clone());
        let row = || Widget::box_(Size::new(200., 200.), Color::WHITE);
        let outer = ListView::new([
            row(),
            Widget::from(SizedBox::new().height(200.).child(nested)),
            row(),
            row(),
            row(),
        ])
        .controller(vertical.clone());
        let mut fixture = Fixture::new(configured(outer, platform));
        assert_eq!(
            (vertical.max_offset(), horizontal.max_offset()),
            (400., 200.)
        );
        for (pan, expected) in [
            (Offset::new(0., -600.), (400., 0.)),
            (Offset::new(0., 600.), (0., 0.)),
            (Offset::new(-800., 0.), (0., 200.)),
            (Offset::new(800., 0.), (0., 0.)),
        ] {
            fixture.fling(CENTER, pan);
            assert_eq!(
                (vertical.offset(), horizontal.offset()),
                expected,
                "{platform:?} {pan:?}"
            );
        }
    }
}
