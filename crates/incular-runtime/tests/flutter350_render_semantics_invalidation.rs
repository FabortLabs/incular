use std::{cell::Cell, rc::Rc};

use incular_accessibility::MobileAccessibilityProjection;
use incular_config::Constraints;
use incular_core::Size;
use incular_rendering::DisplayList;
use incular_runtime::Runtime;
use incular_widgets::{CustomPaint, CustomPainter, Padding, Semantics, SizedBox, Widget};

struct Witness(Rc<Cell<usize>>);

impl CustomPainter for Witness {
    fn paint(&self, _: Size) -> DisplayList {
        self.0.set(self.0.get() + 1);
        DisplayList::new()
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(80., 60.)))
        .unwrap();
}

#[test]
fn marking_live_render_semantics_schedules_one_frame_without_layout_or_paint() {
    let paints = Rc::new(Cell::new(0));
    let canvas: Widget =
        CustomPaint::from_painter(Size::new(80., 60.), Witness(paints.clone())).into();
    let semantics = |label: &'static str| -> Widget {
        Semantics::builder()
            .label(label)
            .child(canvas.clone())
            .build()
            .into()
    };
    let mut runtime = Runtime::new(Padding::all(1., semantics("first")).into()).unwrap();
    runtime.set_platform_semantics_enabled(true);
    let mut projection = MobileAccessibilityProjection::new();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let child = runtime.tree().children(root).unwrap()[0];
    let render = runtime.tree().render_id(child).unwrap();
    let initial = projection
        .sync(runtime.tree().semantics())
        .expect("first semantics");
    let first = initial
        .nodes
        .iter()
        .find(|node| node.semantic.label.as_deref() == Some("first"))
        .unwrap();
    let id = first.semantic.id;
    let before = runtime.tree().diagnostics();
    let paints_before = paints.get();
    assert!(paints_before > 0);
    assert!(!runtime.frame_requested());
    assert_eq!(
        runtime.tree().render_needs_semantics_update(render),
        Some(false)
    );

    assert!(runtime.mark_needs_semantics_update(child));
    assert!(runtime.mark_needs_semantics_update(child));
    assert!(runtime.frame_requested());
    assert_eq!(
        runtime.tree().render_needs_semantics_update(render),
        Some(true)
    );
    assert!(projection.sync(runtime.tree().semantics()).is_none());
    assert_eq!(runtime.tree().render_needs_layout(render), Some(false));
    assert_eq!(runtime.tree().render_needs_paint(render), Some(false));

    frame(&mut runtime);
    assert!(!runtime.frame_requested());
    assert_eq!(
        runtime.tree().render_needs_semantics_update(render),
        Some(false)
    );
    assert_eq!(paints.get(), paints_before);
    assert_eq!(runtime.tree().diagnostics().layouts, before.layouts);
    assert!(projection.sync(runtime.tree().semantics()).is_none());

    // The separate host publication seam sends a real change once on the
    // normal frame; merely queuing it doesn't publish the new label.
    runtime.schedule_update(child, semantics("second")).unwrap();
    assert!(projection.sync(runtime.tree().semantics()).is_none());
    frame(&mut runtime);
    let update = projection
        .sync(runtime.tree().semantics())
        .expect("one new projection");
    assert_eq!(update.nodes.len(), 1);
    assert_eq!(update.nodes[0].semantic.id, id);
    assert_eq!(update.nodes[0].semantic.label.as_deref(), Some("second"));
    assert!(projection.sync(runtime.tree().semantics()).is_none());

    runtime
        .schedule_update(root, Padding::all(1., SizedBox::new()).into())
        .unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.tree().render_needs_semantics_update(render), None);
    assert!(!runtime.frame_requested());
    assert!(!runtime.mark_needs_semantics_update(child));
    assert!(!runtime.frame_requested());
    frame(&mut runtime);
    assert!(
        runtime
            .tree()
            .semantics()
            .iter()
            .all(|(_, node)| node.label.as_deref() != Some("second"))
    );
}

#[test]
fn dormant_semantics_does_not_wake_the_view_but_an_internal_lease_can_collect() {
    let widget = Semantics::builder()
        .label("local semantics")
        .child(SizedBox::new())
        .build();
    let mut runtime = Runtime::new(widget.into()).unwrap();
    runtime.set_platform_semantics_enabled(false);
    frame(&mut runtime);
    assert!(runtime.semantics_owner().is_none());
    let root = runtime.tree().root().unwrap();
    assert!(!runtime.frame_requested());
    assert!(!runtime.mark_needs_semantics_update(root));
    assert!(!runtime.frame_requested());

    // Native observers may attach later. Internal semantics is useful on
    // its own to inspection tooling even with no adapter or callback.
    let _lease = runtime.ensure_semantics();
    assert!(runtime.frame_requested());
    frame(&mut runtime);
    assert!(
        runtime
            .semantics_owner()
            .unwrap()
            .iter()
            .any(|(_, node)| { node.label.as_deref() == Some("local semantics") })
    );
}
