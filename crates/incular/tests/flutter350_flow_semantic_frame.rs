//! Portable accessibility bounds must reflect paint-driven layout in the same frame.
use incular_accessibility::MobileAccessibilityProjection;
use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{Semantics, SizedBox};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(80., 60.)))
        .unwrap();
}

#[test]
fn flow_publishes_moved_semantic_bounds_on_the_paint_only_frame() {
    use incular_animation::AnimationController;
    use incular_core::{Offset, Rect, Transform};
    use incular_widgets::{Flow, FlowDelegate, FlowPaintingContext};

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
