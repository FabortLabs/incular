//! Real touch hits during and after a two-dimensional scroll activity.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    ChildVicinity, DiagonalDragBehavior, Directionality, GestureDetector, RawPointerEvent,
    SizedBox, Text, TwoDimensionalChildDelegate, TwoDimensionalScrollView, Widget,
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};
const CELL: f32 = 200.;

struct Contact {
    runtime: Runtime,
    start: Instant,
    last_time: u64,
    pointer: u64,
}

impl Contact {
    fn frame(&mut self, advance: u64) {
        self.last_time += advance;
        self.runtime
            .run_frame_at(
                Constraints::tight(WINDOW),
                self.start + Duration::from_millis(self.last_time),
            )
            .unwrap();
    }

    fn touch(&mut self, phase: PointerPhase, point: Offset, advance: u64) {
        self.last_time += advance;
        self.runtime.handle_raw_pointer_event(RawPointerEvent::new(
            self.pointer,
            self.pointer,
            PointerDeviceKind::Touch,
            if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            point,
            phase,
            self.start + Duration::from_millis(self.last_time),
        ));
    }

    fn tap(&mut self, point: Offset) {
        self.pointer += 1;
        self.touch(PointerPhase::Down, point, 1);
        self.touch(PointerPhase::Up, point, 1);
        self.frame(50);
    }

    fn fling(&mut self, horizontal: bool) {
        self.pointer += 1;
        let start = Offset::new(400., 300.);
        let point = |step: u32| {
            let delta = 4. * step as f32;
            start
                - if horizontal {
                    Offset::new(delta, 0.)
                } else {
                    Offset::new(0., delta)
                }
        };
        self.touch(PointerPhase::Down, start, 1);
        for step in 1..=50 {
            self.touch(PointerPhase::Move, point(step), 2);
            if step % 8 == 0 {
                self.frame(0);
            }
        }
        self.touch(PointerPhase::Up, point(50), 2);
        self.frame(0);
        self.frame(50);
    }
}

#[test]
fn a_tap_stops_either_axis_without_tapping_its_child_then_the_next_tap_is_delivered() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        for horizontal in [false, true] {
            check_fling_cancellation(platform, horizontal);
        }
    }
}

fn check_fling_cancellation(platform: TargetPlatform, horizontal: bool) {
    let tapped = Rc::new(RefCell::new(Vec::new()));
    let delegate = TwoDimensionalChildDelegate::new(101, 101, {
        let tapped = tapped.clone();
        move |cell| {
            let tapped = tapped.clone();
            Some(Widget::from(
                GestureDetector::new(
                    SizedBox::new()
                        .width(CELL)
                        .height(CELL)
                        .child(Text::new(format!("{cell:?}"))),
                )
                .on_tap_up(move |_| tapped.borrow_mut().push(cell)),
            ))
        }
    });
    let mut view = TwoDimensionalScrollView::new(delegate, CELL, CELL);
    view.scrollable_mut()
        .set_diagonal_drag_behavior(DiagonalDragBehavior::Free);
    let x = view.scrollable().horizontal_controller();
    let y = view.scrollable().vertical_controller();
    let (moved, other) = if horizontal { (&x, &y) } else { (&y, &x) };
    let root = Directionality::new(TextDirection::Ltr, view);
    let runtime = Runtime::new(Widget::environment_scope(platform, root.into())).unwrap();
    let mut contact = Contact {
        runtime,
        start: Instant::now(),
        last_time: 0,
        pointer: 0,
    };
    contact.frame(0);
    assert_eq!((x.offset(), y.offset()), (0., 0.));
    assert_eq!((x.activity_velocity(), y.activity_velocity()), (0., 0.));
    let tap_point = Offset::new(90., 90.);
    contact.tap(tap_point);
    assert_eq!(*tapped.borrow(), [ChildVicinity::new(0, 0)]);

    contact.fling(horizontal);
    assert_eq!(*tapped.borrow(), [ChildVicinity::new(0, 0)]);
    let stopped = moved.offset();
    assert!(
        stopped > 170.,
        "{platform:?}, horizontal {horizontal}: {stopped}"
    );
    assert!(
        moved.activity_velocity() > 1500.,
        "{platform:?}, horizontal {horizontal}: {}",
        moved.activity_velocity()
    );
    assert_eq!((other.offset(), other.activity_velocity()), (0., 0.));

    contact.tap(tap_point);
    assert_eq!(*tapped.borrow(), [ChildVicinity::new(0, 0)]);
    assert_eq!((moved.offset(), moved.activity_velocity()), (stopped, 0.));
    assert_eq!((other.offset(), other.activity_velocity()), (0., 0.));

    contact.tap(tap_point);
    let expected = ChildVicinity::new(
        ((tap_point.x + x.offset()) / CELL).floor() as usize,
        ((tap_point.y + y.offset()) / CELL).floor() as usize,
    );
    assert_eq!(*tapped.borrow(), [ChildVicinity::new(0, 0), expected]);
    assert_eq!((moved.offset(), moved.activity_velocity()), (stopped, 0.));
    assert_eq!((other.offset(), other.activity_velocity()), (0., 0.));
}

#[test]
fn configured_down_includes_the_first_physical_drag_delta_on_each_axis() {
    use incular_core::DragStartBehavior;

    for horizontal in [false, true] {
        for (behavior, expected) in [
            (DragStartBehavior::Start, 0.),
            (DragStartBehavior::Down, 60.),
        ] {
            let delegate = TwoDimensionalChildDelegate::new(30, 30, |_| {
                Some(SizedBox::new().width(CELL).height(CELL).into())
            });
            let view =
                TwoDimensionalScrollView::new(delegate, CELL, CELL).drag_start_behavior(behavior);
            let x = view.scrollable().horizontal_controller();
            let y = view.scrollable().vertical_controller();
            let (moved, other) = if horizontal { (&x, &y) } else { (&y, &x) };
            let runtime =
                Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
            let mut contact = Contact {
                runtime,
                start: Instant::now(),
                last_time: 0,
                pointer: 1,
            };
            contact.frame(0);
            let first = Offset::new(400., 300.);
            let next = first
                - if horizontal {
                    Offset::new(60., 0.)
                } else {
                    Offset::new(0., 60.)
                };
            contact.touch(PointerPhase::Down, first, 1);
            contact.touch(PointerPhase::Move, next, 20);
            assert_eq!(
                moved.offset(),
                expected,
                "{behavior:?}, horizontal={horizontal}"
            );
            assert_eq!(other.offset(), 0.);
            contact.touch(PointerPhase::Cancel, next, 1);
        }
    }
}
