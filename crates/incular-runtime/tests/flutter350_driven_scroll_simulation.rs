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
