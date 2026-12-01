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
        self.release_trackpad_fling(place, move_by, 500.);
        self.settle();
    }

    fn release_trackpad_fling(&mut self, place: Offset, move_by: Offset, speed: f32) {
        // WidgetTester.trackpadFling: 50 intervals at the requested speed,
        // absolute pan samples, and frames about every 16 ms.
        self.pointer += 1;
        let length = move_by.x.hypot(move_by.y);
        let tick = Duration::from_secs_f32(length / (50. * speed));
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
    }

    fn settle(&mut self) {
        for _ in 0..360 {
            self.frame();
            self.now += Duration::from_millis(16);
            if !self.runtime.frame_requested() {
                return;
            }
        }
        panic!("scroll did not settle");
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

impl Fixture {
    fn pointer_event(
        &mut self,
        pointer: u64,
        kind: incular_core::PointerDeviceKind,
        phase: incular_core::PointerPhase,
        position: Offset,
    ) {
        use incular_core::{
            PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, PointerSampleMetadata,
        };
        let pressed = phase == PointerPhase::Down
            || (kind == PointerDeviceKind::Touch && phase == PointerPhase::Move);
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer,
                device: if kind == PointerDeviceKind::Mouse {
                    14
                } else {
                    15
                },
                kind,
                position,
                phase,
                buttons: if pressed { PRIMARY_POINTER_BUTTON } else { 0 },
                button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                    .then_some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
            },
            self.then + self.now,
        );
    }

    fn hover(&mut self, position: Offset) {
        use incular_core::{PointerDeviceKind::Mouse, PointerPhase::Move};
        use incular_platform::{HoverDeviceChange, HoverDeviceEvent, PlatformEvent};
        let event = |change| {
            PlatformEvent::HoverDevice(HoverDeviceEvent {
                pointer: 14,
                device: 14,
                kind: Mouse,
                position,
                change,
            })
        };
        self.runtime
            .handle_platform_event(event(HoverDeviceChange::Added));
        self.pointer_event(14, Mouse, Move, position + Offset::new(1., 1.));
        self.runtime
            .handle_platform_event(event(HoverDeviceChange::Removed));
    }

    fn tap(&mut self, id: u64, position: Offset) {
        use incular_core::{
            PointerDeviceKind::Touch,
            PointerPhase::{Down, Up},
        };
        self.pointer_event(id, Touch, Down, position);
        self.now += Duration::from_millis(1);
        self.pointer_event(id, Touch, Up, position);
    }

    fn release_vertical_touch_fling(&mut self, id: u64, distance: f32, speed: f32) {
        use incular_core::{
            PointerDeviceKind::Touch,
            PointerPhase::{Down, Move, Up},
        };
        let interval = Duration::from_secs_f32(distance.abs() / (50. * speed));
        let mut last_frame = self.now;
        self.pointer_event(id, Touch, Down, CENTER);
        for i in 0..=50 {
            self.pointer_event(
                id,
                Touch,
                Move,
                CENTER + Offset::new(0., distance * i as f32 / 50.),
            );
            self.now += interval;
            if self.now - last_frame > Duration::from_millis(16) {
                self.frame();
                last_frame = self.now;
            }
        }
        self.pointer_event(id, Touch, Up, CENTER + Offset::new(0., distance));
    }
}

#[test]
fn trackpad_motion_keeps_child_hover_and_taps_live_while_touch_motion_does_not() {
    use incular_core::{
        PointerDeviceKind::Touch,
        PointerPhase::{Down, Move, Up},
    };
    use incular_widgets::{GestureDetector, HitTestBehavior, MouseRegion, Text};
    use std::{cell::Cell, rc::Rc};

    let controller = ScrollController::new();
    let hovered = Rc::new(Cell::new(None));
    let tapped = Rc::new(Cell::new(None));
    let rows = (0..30).map(|index| {
        let hovered = hovered.clone();
        let tapped = tapped.clone();
        SizedBox::new().height(100.).child(
            MouseRegion::new(
                GestureDetector::new(Text::new(index.to_string()))
                    .behavior(HitTestBehavior::Opaque)
                    .on_tap(move || tapped.set(Some(index))),
            )
            .on_hover(move |_| hovered.set(Some(index))),
        )
    });
    let list = ListView::new(rows).controller(controller.clone());
    let mut fixture = Fixture::new(configured(list, TargetPlatform::Android));
    let row_three = || {
        let point = Offset::new(10., 350. - controller.offset());
        assert!(
            (0. ..VIEW.height).contains(&point.y),
            "row three at {point:?}"
        );
        point
    };

    fixture.pointer_event(1, Touch, Down, CENTER);
    fixture.frame();
    fixture.now += Duration::from_millis(16);
    fixture.pointer_event(1, Touch, Move, CENTER + Offset::new(0., 200.));
    fixture.frame();
    assert!(controller.is_scrolling());
    fixture.hover(row_three());
    assert_eq!(hovered.get(), None);
    fixture.pointer_event(1, Touch, Up, CENTER + Offset::new(0., 200.));
    fixture.frame();

    fixture.release_vertical_touch_fling(2, -200., 1000.);
    fixture.frame();
    fixture.now += Duration::from_millis(100);
    fixture.frame();
    assert!(controller.is_scrolling());
    fixture.tap(3, row_three());
    assert_eq!(tapped.get(), None);
    fixture.settle();

    controller.jump_to(0.);
    fixture.frame();
    assert_eq!(controller.offset(), 0.);
    fixture.pointer += 1;
    fixture.sample(CENTER, PointerPanZoomPhase::Start);
    fixture.frame();
    fixture.sample(
        CENTER,
        PointerPanZoomPhase::Update {
            pan: Offset::new(0., 200.),
            rotation: 0.,
            scale: 1.,
        },
    );
    fixture.frame();
    assert!(controller.is_scrolling());
    fixture.hover(row_three());
    assert_eq!(hovered.get(), Some(3));
    fixture.sample(CENTER, PointerPanZoomPhase::End);
    fixture.frame();

    fixture.release_trackpad_fling(CENTER, Offset::new(0., -200.), 1000.);
    fixture.frame();
    fixture.now += Duration::from_millis(100);
    fixture.frame();
    assert!(controller.is_scrolling());
    fixture.tap(4, row_three());
    assert_eq!(tapped.get(), Some(3));
    fixture.settle();
}
