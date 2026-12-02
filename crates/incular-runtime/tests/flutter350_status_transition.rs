use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_animation::{AnimationController, AnimationStatus};
use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{SizedBox, Stack, StatusTransitionWidget, Widget};

type Trace = Rc<RefCell<Vec<AnimationStatus>>>;

fn stage(controller: &AnimationController, trace: &Trace) -> Widget {
    Stack::new([StatusTransitionWidget::new(controller.clone(), {
        let trace = trace.clone();
        move |_, status| {
            trace.borrow_mut().push(status);
            Widget::from(SizedBox::expand()).with_key("status-child")
        }
    })])
    .into()
}

fn draw(runtime: &mut Runtime, base: Instant, elapsed_ms: u64) {
    runtime
        .run_frame_at(
            Constraints::tight(Size::new(800., 600.)),
            base + Duration::from_millis(elapsed_ms),
        )
        .unwrap();
}

/// Flutter widget status_transitions_test.dart:18, with a retained child
/// identity across controller handoff and a final unmount control.
#[test]
fn builds_only_for_status_changes_and_unsubscribes_the_old_controller() {
    use AnimationStatus::{Completed, Dismissed, Forward};
    let base = Instant::now();
    let trace = Trace::default();
    let first = AnimationController::new(Duration::from_secs(1)).with_vsync();
    let second = AnimationController::new(Duration::from_secs(1)).with_vsync();
    let mut runtime = Runtime::new(stage(&first, &trace)).unwrap();
    draw(&mut runtime, base, 0);
    assert_eq!(trace.take(), [Dismissed]);
    let child = runtime
        .tree()
        .element_with_key(&"status-child".into())
        .unwrap();

    let _ = first.forward_on_next_tick();
    assert!(trace.borrow().is_empty());
    draw(&mut runtime, base, 16);
    assert_eq!(trace.take(), [Forward]);
    for elapsed in [116, 966] {
        draw(&mut runtime, base, elapsed);
        assert!(trace.borrow().is_empty(), "intermediate value at {elapsed}");
    }
    draw(&mut runtime, base, 1066);
    assert_eq!(trace.take(), [Completed]);
    let _ = first.forward_on_next_tick();
    draw(&mut runtime, base, 1166);
    first.stop();
    draw(&mut runtime, base, 1266);
    assert!(trace.borrow().is_empty());

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, stage(&second, &trace))
        .unwrap();
    draw(&mut runtime, base, 1282);
    assert_eq!(trace.take(), [Dismissed]);
    assert_eq!(
        runtime.tree().element_with_key(&"status-child".into()),
        Some(child)
    );
    let _ = first.reverse_on_next_tick();
    draw(&mut runtime, base, 1382);
    assert!(
        trace.borrow().is_empty(),
        "the previous controller is detached"
    );
    let _ = second.forward_on_next_tick();
    draw(&mut runtime, base, 1482);
    assert_eq!(trace.take(), [Forward]);

    runtime
        .schedule_update(root, Stack::new(Vec::<Widget>::new()).into())
        .unwrap();
    draw(&mut runtime, base, 1498);
    second.set_value(1.);
    draw(&mut runtime, base, 1514);
    assert!(
        trace.borrow().is_empty(),
        "the unmounted transition is detached"
    );
    first.stop();
    second.stop();
}

#[test]
fn self_ticking_animations_do_not_rebuild_on_intermediate_values() {
    use AnimationStatus::{Completed, Dismissed, Forward};
    let trace = Trace::default();
    let animation = AnimationController::new(Duration::from_secs(1));
    let mut runtime = Runtime::new(stage(&animation, &trace)).unwrap();
    let base = Instant::now();
    draw(&mut runtime, base, 0);
    assert_eq!(trace.take(), [Dismissed]);
    let _ = animation.forward_on_next_tick();
    draw(&mut runtime, base, 10);
    assert_eq!(trace.take(), [Forward]);
    draw(&mut runtime, base, 510);
    assert!((animation.value() - 0.5).abs() < 1e-6);
    assert!(trace.borrow().is_empty());
    draw(&mut runtime, base, 1010);
    assert_eq!(animation.value(), 1.);
    assert!(trace.borrow().is_empty(), "the exact end is still Forward");
    draw(&mut runtime, base, 1011);
    assert_eq!(trace.take(), [Completed]);
}
