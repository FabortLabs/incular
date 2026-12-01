//! Mounted chronological samples for Flutter's DrivenScrollActivity.simulation.
use std::time::Duration;

use incular_animation::{GravitySimulation, Simulation};
use incular_config::{Constraints, TextDirection};
use incular_core::{Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{Directionality, ListView, ScrollController, SizedBox};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn scene(controller: &ScrollController) -> Runtime {
    let list =
        ListView::new((0..10).map(|_| SizedBox::new().height(100.))).controller(controller.clone());
    Runtime::new(Directionality::new(TextDirection::Ltr, list).into()).unwrap()
}

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime.run_frame_at(Constraints::tight(VIEW), now).unwrap();
}

#[test]
fn driven_gravity_is_sampled_in_absolute_pixels_at_the_reference_times() {
    let controller = ScrollController::new();
    let mut runtime = scene(&controller);
    let now = Instant::now();
    frame(&mut runtime, now);
    assert_eq!(controller.max_offset(), 400.);
    let drive = controller.animate_with_simulation(GravitySimulation::new(9.8, 0., 1000., 0.));
    assert!(controller.is_scrolling());
    assert!(!drive.is_complete());
    for (seconds, expected) in [(0, 0.), (1, 4.9), (2, 19.6)] {
        frame(&mut runtime, now + Duration::from_secs(seconds));
        assert!((controller.offset() - expected).abs() < 0.00001);
        assert!(!drive.is_complete());
    }

    assert!(controller.jump_to(35.));
    frame(&mut runtime, now + Duration::from_secs(3));
    assert!(drive.is_complete());
    assert!(!controller.is_scrolling());
    assert_eq!(controller.offset(), 35.);
}

#[test]
fn a_custom_simulation_uses_its_own_origin_and_stops_at_the_live_edge() {
    let controller = ScrollController::new();
    let mut runtime = scene(&controller);
    let now = Instant::now();
    frame(&mut runtime, now);

    let drive = controller.animate_with_simulation(GravitySimulation::new(400., 25., 1000., 0.));
    frame(&mut runtime, now);
    assert_eq!(controller.offset(), 25.);
    assert!(!drive.is_complete());
    frame(&mut runtime, now + Duration::from_secs(1));
    assert_eq!(controller.offset(), 225.);
    frame(&mut runtime, now + Duration::from_secs(2));
    assert_eq!(controller.offset(), 400.);
    assert!(drive.is_complete());
    assert!(!controller.is_scrolling());
}

#[test]
fn detached_and_reduced_motion_positions_do_not_start_arbitrary_motion() {
    let controller = ScrollController::new();
    struct MustNotRun;
    impl Simulation for MustNotRun {
        fn position(&self, _: Duration) -> f32 {
            panic!("simulation position sampled")
        }
        fn velocity(&self, _: Duration) -> f32 {
            panic!("simulation velocity sampled")
        }
        fn is_done(&self, _: Duration) -> bool {
            panic!("simulation completion sampled")
        }
    }
    assert!(controller.animate_with_simulation(MustNotRun).is_complete());

    let mut runtime = scene(&controller);
    let mut environment = runtime.environment();
    environment.reduced_motion = true;
    runtime.set_environment(environment);
    let now = Instant::now();
    frame(&mut runtime, now);
    let drive = controller.animate_with_simulation(MustNotRun);
    assert!(controller.is_scrolling());
    frame(&mut runtime, now + Duration::from_millis(16));
    assert_eq!(controller.offset(), 0.);
    assert!(drive.is_complete());
    assert!(!controller.is_scrolling());
}

struct LinearTo(f32);

impl Simulation for LinearTo {
    fn position(&self, time: Duration) -> f32 {
        self.0 * (time.as_secs_f32() * 10.).min(1.)
    }

    fn velocity(&self, _: Duration) -> f32 {
        self.0 * 10.
    }

    fn is_done(&self, time: Duration) -> bool {
        time >= Duration::from_millis(100)
    }
}

#[test]
fn a_drive_can_apply_its_own_boundary_and_finish_without_overscroll() {
    use incular_scroll::{ScrollDriveMove, ScrollDriveSample, ScrollNotificationType};
    use std::{cell::RefCell, rc::Rc};

    let controller = ScrollController::new();
    let mut runtime = scene(&controller);
    let now = Instant::now();
    frame(&mut runtime, now);
    let end = controller.max_offset();
    let overscroll = Rc::new(RefCell::new(Vec::new()));
    let events = overscroll.clone();
    let _subscription = controller.add_listener(move |notification| {
        if notification.kind == ScrollNotificationType::Overscroll {
            events.borrow_mut().push(notification.overscroll);
        }
        false
    });

    let fallback = controller.animate_with_simulation(LinearTo(end + 10.));
    frame(&mut runtime, now);
    frame(&mut runtime, now + Duration::from_millis(100));
    assert_eq!(*overscroll.borrow(), [10.]);
    assert_eq!(controller.offset(), end);
    assert!(fallback.is_complete());

    overscroll.borrow_mut().clear();
    assert!(controller.jump_to(0.));
    let samples = Rc::new(RefCell::new(Vec::new()));
    let captured = samples.clone();
    let overridden = controller.animate_with_simulation_and_move(
        LinearTo(end + 10.),
        move |sample: ScrollDriveSample| {
            captured.borrow_mut().push(sample);
            if sample.velocity >= 0. && sample.position > sample.metrics.max_scroll_extent {
                ScrollDriveMove::FinishAt(sample.metrics.max_scroll_extent)
            } else {
                ScrollDriveMove::Continue(sample.position)
            }
        },
    );
    frame(&mut runtime, now + Duration::from_millis(200));
    frame(&mut runtime, now + Duration::from_millis(300));

    assert!(overscroll.borrow().is_empty());
    assert_eq!(controller.offset(), end);
    assert!(overridden.is_complete());
    let samples = samples.borrow();
    assert_eq!(samples.len(), 2);
    assert_eq!(samples[1].position, end + 10.);
    assert_eq!(samples[1].metrics.pixels, 0.);
    assert_eq!(samples[1].metrics.max_scroll_extent, end);
    assert!(samples[1].velocity > 0.);
}

#[test]
fn a_drive_reports_an_outward_attempt_even_if_the_pixels_cannot_move() {
    use incular_scroll::ScrollNotificationType::{End, Overscroll, Start, Update};
    use std::{cell::RefCell, rc::Rc};

    let controller = ScrollController::new();
    let mut runtime = scene(&controller);
    let now = Instant::now();
    frame(&mut runtime, now);
    assert!(controller.jump_to(400.));
    frame(&mut runtime, now);
    let events = Rc::new(RefCell::new(Vec::new()));
    let captured = events.clone();
    let _subscription = controller.add_listener(move |notice| {
        if matches!(notice.kind, Start | Update | End | Overscroll) {
            captured.borrow_mut().push((notice.kind, notice.overscroll));
        }
        false
    });
    let drive = controller.animate_with_simulation(GravitySimulation::new(0., 410., 1000., 0.));
    frame(&mut runtime, now);
    assert_eq!(
        *events.borrow(),
        [(Start, 0.), (Overscroll, 10.), (End, 0.)]
    );
    assert_eq!(controller.offset(), 400.);
    assert!(drive.is_complete());
}

#[test]
fn a_custom_trajectory_can_reverse_after_touching_the_exact_edge() {
    struct TurnAtEdge;
    impl Simulation for TurnAtEdge {
        fn position(&self, time: Duration) -> f32 {
            400. - 100. * (time.as_secs_f32() - 0.1).abs()
        }
        fn velocity(&self, time: Duration) -> f32 {
            if time < Duration::from_millis(100) {
                100.
            } else {
                -100.
            }
        }
        fn is_done(&self, time: Duration) -> bool {
            time >= Duration::from_millis(200)
        }
    }

    let controller = ScrollController::new();
    let mut runtime = scene(&controller);
    let now = Instant::now();
    frame(&mut runtime, now);
    let drive = controller.animate_with_simulation(TurnAtEdge);
    frame(&mut runtime, now);
    assert_eq!(controller.offset(), 390.);
    frame(&mut runtime, now + Duration::from_millis(100));
    assert_eq!(controller.offset(), 400.);
    assert!(!drive.is_complete());
    frame(&mut runtime, now + Duration::from_millis(200));
    assert_eq!(controller.offset(), 390.);
    assert!(drive.is_complete());
}

#[test]
fn a_reentrant_simulation_sample_does_not_overwrite_an_independent_move() {
    struct EditingSimulation(ScrollController);
    impl Simulation for EditingSimulation {
        fn position(&self, time: Duration) -> f32 {
            if time.is_zero() {
                0.
            } else {
                assert!(self.0.jump_to_position(73.));
                200.
            }
        }
        fn velocity(&self, _: Duration) -> f32 {
            0.
        }
        fn is_done(&self, _: Duration) -> bool {
            false
        }
    }

    let controller = ScrollController::new();
    let mut runtime = scene(&controller);
    let now = Instant::now();
    frame(&mut runtime, now);
    let drive = controller.animate_with_simulation(EditingSimulation(controller.clone()));
    frame(&mut runtime, now);
    frame(&mut runtime, now + Duration::from_millis(100));
    assert_eq!(controller.offset(), 73.);
    assert!(drive.is_complete());
    assert!(!controller.is_scrolling());
}

#[test]
fn overscroll_distinguishes_terminal_and_in_flight_activity_velocity() {
    use incular_scroll::ScrollNotificationType::Overscroll;
    use std::{cell::RefCell, rc::Rc};

    for (milliseconds, expected_amount, expected_velocity) in [(100, 10., 0.), (99, 5.9, 4100.)] {
        let controller = ScrollController::new();
        let mut runtime = scene(&controller);
        let now = Instant::now();
        frame(&mut runtime, now);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let record = seen.clone();
        let live = controller.clone();
        let _subscription = controller.add_listener(move |notice| {
            if notice.kind == Overscroll {
                record.borrow_mut().push((
                    notice.overscroll,
                    notice.velocity,
                    live.activity_velocity(),
                ));
            }
            false
        });
        let drive = controller.animate_with_simulation(LinearTo(410.));
        frame(&mut runtime, now);
        assert_eq!(controller.offset(), 0.);
        frame(&mut runtime, now + Duration::from_millis(milliseconds));
        assert_eq!(controller.offset(), 400.);
        assert!(drive.is_complete());
        let trace = seen.borrow();
        assert_eq!(trace.len(), 1);
        let (amount, notification_velocity, position_velocity) = trace[0];
        assert!((amount - expected_amount).abs() < 0.001);
        assert_eq!(
            notification_velocity, expected_velocity,
            "time={milliseconds}"
        );
        assert_eq!(position_velocity, expected_velocity, "time={milliseconds}");
    }
}
