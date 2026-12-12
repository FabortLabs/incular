//! Render-pipeline invalidation and lifetime cases from rendering/object_test.dart.

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_widgets::{
    Center, ColoredBox, RepaintBoundary, SizedBox, Widget,
    internal::{Key, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

#[cfg(debug_assertions)]
#[test]
fn retained_pipeline_owner_reports_its_actual_lifetime() {
    use incular_core::memory::allocations::{MemoryAllocations, ObjectEventKind};
    use std::{cell::RefCell, rc::Rc};

    let seen = Rc::new(RefCell::new(Vec::new()));
    let _listener = MemoryAllocations::current().add_listener({
        let seen = seen.clone();
        move |event| {
            if event.class_name == "WidgetTree" {
                seen.borrow_mut().push(event);
            }
        }
    });

    let mut tree = WidgetTree::new();
    assert!(tree.root().is_none());
    assert_eq!(seen.borrow().len(), 1);
    let created = seen.borrow()[0];
    assert_eq!(created.kind, ObjectEventKind::Created);
    assert_eq!(created.library, "rendering");

    tree.mount(SizedBox::new().into()).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let _ = tree.paint();
    tree.mount(SizedBox::new().into()).unwrap();
    assert_eq!(
        seen.borrow().len(),
        1,
        "replacing a root does not replace the owner"
    );
    drop(tree);

    let events = seen.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].kind, ObjectEventKind::Disposed);
    assert_eq!(events[1].id, created.id);
}

#[test]
fn a_layout_change_marks_a_live_render_until_the_layout_flush() {
    let mut tree = WidgetTree::new();
    let layout = |width| Widget::from(SizedBox::new().width(width).height(20.)).with_key("target");
    tree.mount(Center::new(RepaintBoundary::new(layout(20.))).into())
        .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let target = tree.element_with_key(&Key::from("target")).unwrap();
    let render = tree.render_id(target).unwrap();

    assert_eq!(tree.render_needs_layout(render), Some(false));
    assert_eq!(
        tree.element_bounds(target).unwrap().size,
        Size::new(20., 20.)
    );
    tree.update(target, layout(5.)).unwrap();
    assert_eq!(tree.render_needs_layout(render), Some(true));
    assert_eq!(
        tree.element_bounds(target).unwrap().size,
        Size::new(20., 20.)
    );

    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(tree.render_needs_layout(render), Some(false));
    assert_eq!(tree.render_id(target), Some(render));
    assert_eq!(
        tree.element_bounds(target).unwrap().size,
        Size::new(5., 20.)
    );
}

#[test]
fn a_repaint_boundary_consumes_its_pending_paint_without_relayout() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(RepaintBoundary::new(ColoredBox::empty(Color::rgba(185, 35, 15, 255))).into())
        .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let first = tree.paint();
    let render = tree.render_id(root).unwrap();
    assert!(!first.commands().is_empty());
    assert_eq!(tree.render_needs_paint(render), Some(false));

    let clean = tree.diagnostics();
    tree.mark_paint(root).unwrap();
    assert_eq!(tree.render_needs_paint(render), Some(true));
    assert_eq!(tree.render_needs_layout(render), Some(false));
    let painted = tree.paint();
    assert_eq!(painted.commands(), first.commands());
    assert_eq!(tree.render_needs_paint(render), Some(false));
    assert_eq!(tree.diagnostics().layouts, clean.layouts);
    assert!(tree.diagnostics().paints > clean.paints);
}
