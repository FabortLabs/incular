//! Portable accessibility bounds must reflect paint-driven layout in the same frame.
use incular_accessibility::MobileAccessibilityProjection;
use incular_animation::AnimationController;
use incular_config::Constraints;
use incular_core::{Offset, Rect, Size, Transform};
use incular_rendering::DisplayList;
use incular_runtime::Runtime;
use incular_widgets::{Flow, FlowDelegate, FlowPaintingContext, Semantics, SizedBox};

fn frame(runtime: &mut Runtime) -> DisplayList {
    runtime
        .run_frame(Constraints::tight(Size::new(80., 60.)))
        .unwrap()
        .0
}

struct ShiftFlow(AnimationController);
impl FlowDelegate for ShiftFlow {
    fn get_constraints_for_child(&self, _: usize, _: Constraints) -> Constraints {
        Constraints::tight(Size::new(20., 20.))
    }
    fn paint_children(&self, context: &mut FlowPaintingContext<'_>) {
        context.paint_child(
            0,
            Transform::translation(Offset::new(self.0.value(), 20.)),
            1.,
        );
    }
    fn should_repaint(&self, old: &Self) -> bool {
        self.0 != old.0
    }
}

#[test]
fn flow_publishes_moved_semantic_bounds_on_the_paint_only_frame() {
    let shift = AnimationController::unbounded();
    shift.set_value(10.);
    let leaf = Semantics::new(SizedBox::expand())
        .container(true)
        .label("moving");
    let mut runtime = Runtime::new(
        Flow::new(ShiftFlow(shift.clone()), [leaf])
            .repaint(shift.clone())
            .into(),
    )
    .unwrap();
    runtime.set_platform_semantics_enabled(true);
    let mut projection = MobileAccessibilityProjection::new();
    let mut retained = None;
    let mut layout_count = None;
    for x in [10., 50.] {
        shift.set_value(x);
        frame(&mut runtime);
        let layouts = runtime.tree().diagnostics().layouts;
        assert_eq!(*layout_count.get_or_insert(layouts), layouts);
        let update = projection
            .sync(runtime.tree().semantics())
            .expect("one semantic frame per move");
        let semantic = &update
            .nodes
            .iter()
            .find(|node| node.semantic.label.as_deref() == Some("moving"))
            .expect("moving node")
            .semantic;
        assert_eq!(*retained.get_or_insert(semantic.id), semantic.id);
        assert_eq!(
            semantic.bounds,
            Rect::from_origin_size(Offset::new(x, 20.), Size::new(20., 20.))
        );
    }
    assert!(projection.sync(runtime.tree().semantics()).is_none());
    assert!(!runtime.tree().has_pending_semantics_update());
    frame(&mut runtime);
    assert!(projection.sync(runtime.tree().semantics()).is_none());
}

#[test]
fn debugger_outline_matches_the_new_semantic_target_on_the_same_frame() {
    use incular_config::TextDirection;
    use incular_core::{PRIMARY_POINTER_BUTTON, PointerPhase, time::Instant};
    use incular_gestures::{PointerDeviceKind, RawPointerEvent};
    use incular_rendering::PaintCommand;
    use incular_widgets::{Directionality, SemanticsDebugger};
    use std::{cell::Cell, rc::Rc, time::Duration};

    let shift = AnimationController::unbounded();
    shift.set_value(10.);
    let taps = Rc::new(Cell::new(0));
    let leaf = Semantics::new(SizedBox::expand())
        .container(true)
        .label("moving")
        .on_tap({
            let taps = Rc::clone(&taps);
            move || taps.set(taps.get() + 1)
        });
    let content = Flow::new(ShiftFlow(shift.clone()), [leaf]).repaint(shift.clone());
    let mut runtime = Runtime::new(
        Directionality::new(TextDirection::Ltr, SemanticsDebugger::new(content)).into(),
    )
    .unwrap();
    runtime.set_platform_semantics_enabled(false);
    let _ = frame(&mut runtime);

    shift.set_value(50.);
    let display = frame(&mut runtime);
    let target = runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.label.as_deref() == Some("moving"))
        .unwrap()
        .1
        .bounds;
    assert_eq!(
        target,
        Rect::from_origin_size(Offset::new(50., 20.), Size::new(20., 20.))
    );
    let outlines = display
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Border { rrect, .. } if rrect.rect.size == target.size => {
                Some(rrect.rect.origin)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(outlines, [target.origin]);
    assert!(
        !runtime.frame_requested(),
        "no repair frame for the outline"
    );

    let now = Instant::now();
    for (step, (x, expected)) in [(20., 0), (60., 1)].into_iter().enumerate() {
        for (phase, ms, buttons) in [
            (PointerPhase::Down, 0, PRIMARY_POINTER_BUTTON),
            (PointerPhase::Up, 5, 0),
        ] {
            runtime.handle_raw_pointer_event(RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                buttons,
                Offset::new(x, 30.),
                phase,
                now + Duration::from_millis(400 * step as u64 + ms),
            ));
        }
        assert_eq!(taps.get(), expected);
    }
}
