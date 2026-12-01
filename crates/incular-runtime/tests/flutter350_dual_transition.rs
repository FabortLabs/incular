//! Four mounted lifecycle and interruption cases from dual_transition_builder_test.dart.
use std::{cell::Cell, rc::Rc, time::Duration};

use incular_animation::AnimationController;
use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_widgets::{Center, DualTransitionBuilder, Opacity, StatefulBuilder, Transform, Widget};

const GREEN: Color = Color::rgba(0, 255, 0, 255);
const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};

struct Probe {
    runtime: Runtime,
    controller: AnimationController,
    time: Instant,
    running: Rc<Cell<(f32, f32)>>,
}

impl Probe {
    fn new(value: f32) -> Self {
        let controller = AnimationController::new(Duration::from_millis(300));
        controller.set_value(value);
        let running = Rc::new(Cell::new((f32::NAN, f32::NAN)));
        let body = Widget::from(StatefulBuilder::new(|_, _| {
            Widget::box_(Size::new(100., 100.), GREEN).with_key("dual-box")
        }))
        .with_key("dual-state");
        let forward = running.clone();
        let reverse = running.clone();
        let dual = DualTransitionBuilder::new(
            controller.clone(),
            move |_, value, child| {
                forward.set((value, forward.get().1));
                Transform::scale(value, child.unwrap()).into()
            },
            move |_, value, child| {
                let opacity = 1. - value;
                reverse.set((reverse.get().0, opacity));
                Opacity::new(opacity, child.unwrap()).into()
            },
        )
        .child(body);
        Self {
            runtime: Runtime::new(Center::new(dual).into()).unwrap(),
            controller,
            time: Instant::now(),
            running,
        }
    }

    fn forward(&mut self) {
        self.controller.forward(self.time);
    }

    fn reverse(&mut self) {
        self.controller.reverse(self.time);
    }

    fn frame(&mut self, advance: u64) -> (f32, f32) {
        self.time += Duration::from_millis(advance);
        let (display, _) = self
            .runtime
            .run_frame_at(Constraints::tight(SIZE), self.time)
            .unwrap();
        let (scale, opacity) = self.running.get();
        let node = self
            .runtime
            .tree()
            .element_with_key(&"dual-box".into())
            .unwrap();
        let (matrix, size) = self.runtime.tree().element_paint_geometry(node).unwrap();
        assert_eq!(size, Size::new(100., 100.));
        assert!((matrix.columns()[0] - f64::from(scale)).abs() < 1e-5);
        if scale > 0. && opacity > 0. && opacity < 1. {
            assert!(
                display.commands().iter().any(|command| matches!(
                    command, PaintCommand::PushOpacity { alpha, .. }
                        if (*alpha - (opacity * 255.).round() / 255.).abs() < 1e-5
                )),
                "drawn group opacity {opacity}: {:?}",
                display.commands()
            );
        }
        (scale, opacity)
    }
}

fn same(actual: (f32, f32), expected: (f32, f32)) {
    assert!(
        (actual.0 - expected.0).abs() < 1e-5 && (actual.1 - expected.1).abs() < 1e-5,
        "{actual:?} expected {expected:?}"
    );
}

#[test]
fn the_mounted_scale_and_fade_follow_complete_forward_and_reverse_runs() {
    let mut p = Probe::new(0.);
    same(p.frame(0), (0., 1.));
    p.forward();
    same(p.frame(0), (0., 1.));
    same(p.frame(150), (0.5, 1.));
    same(p.frame(150), (1., 1.));
    same(p.frame(16), (1., 1.));
    p.reverse();
    same(p.frame(0), (1., 1.));
    same(p.frame(150), (1., 0.5));
    // At exactly 300 ms the controller has its endpoint value but
    // remains reversing; only the following tick resets the pair.
    same(p.frame(150), (1., 0.));
    same(p.frame(16), (0., 1.));
}

#[test]
fn mounting_the_transitions_does_not_replace_the_stateful_child() {
    let mut p = Probe::new(0.);
    p.frame(0);
    let id = p
        .runtime
        .tree()
        .element_with_key(&"dual-state".into())
        .unwrap();
    p.forward();
    for advance in [0, 150, 150, 16] {
        p.frame(advance);
        assert_eq!(
            p.runtime.tree().element_with_key(&"dual-state".into()),
            Some(id)
        );
    }
    p.reverse();
    for advance in [0, 150, 150, 16] {
        p.frame(advance);
        assert_eq!(
            p.runtime.tree().element_with_key(&"dual-state".into()),
            Some(id)
        );
    }
}

#[test]
fn interrupting_forward_plays_the_same_scale_backwards() {
    let mut p = Probe::new(0.);
    same(p.frame(0), (0., 1.));
    p.forward();
    p.frame(0);
    same(p.frame(150), (0.5, 1.));
    p.reverse();
    same(p.running.get(), (0.5, 1.));
    same(p.frame(0), (0.5, 1.));
    same(p.frame(75), (0.25, 1.));
    same(p.frame(75), (0., 1.));
    same(p.frame(16), (0., 1.));
}

#[test]
fn interrupting_reverse_plays_the_same_fade_backwards() {
    let mut p = Probe::new(1.);
    same(p.frame(0), (1., 1.));
    p.reverse();
    p.frame(0);
    same(p.frame(150), (1., 0.5));
    p.forward();
    same(p.running.get(), (1., 0.5));
    same(p.frame(0), (1., 0.5));
    same(p.frame(75), (1., 0.75));
    same(p.frame(75), (1., 1.));
    same(p.frame(16), (1., 1.));
}
