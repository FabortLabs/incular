use std::{
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{Color, Size};

use super::{DirtyFlags, WidgetTree};
use crate::{
    Center, CustomSingleChildLayout, LayoutBuilder, Row, SingleChildLayoutDelegate, SizedBox,
    TextDirection, Widget,
};

struct LayoutProbe(Rc<RefCell<Vec<Constraints>>>);

impl SingleChildLayoutDelegate for LayoutProbe {
    fn get_size(&self, constraints: Constraints) -> Size {
        self.0.borrow_mut().push(constraints);
        constraints.constrain(Size::new(35., 25.))
    }

    fn should_relayout(&self, old: &Self) -> bool {
        !Rc::ptr_eq(&self.0, &old.0)
    }
}

// rendering/mutations_test.dart:101. Drive the actual layout-dirty path, not
// the public paint invalidation path. A reused arena slot is a different node.
#[test]
fn a_disposed_render_cannot_request_layout_on_a_reused_slot() {
    let row =
        |children: Vec<Widget>| Widget::from(Row::new(children).text_direction(TextDirection::Ltr));
    let limits = Constraints::tight(Size::new(120., 60.));
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(row(vec![Widget::box_(Size::new(20., 20.), Color::WHITE)]))
        .unwrap();
    tree.layout(limits).unwrap();
    let old = tree.render_id(tree.children(root).unwrap()[0]).unwrap();

    tree.update(root, row(vec![])).unwrap();
    tree.layout(limits).unwrap();
    assert_eq!(tree.render_needs_layout(old), None);
    let actual_layouts = Rc::new(RefCell::new(Vec::new()));
    let replacement = CustomSingleChildLayout::without_child(LayoutProbe(actual_layouts.clone()));
    tree.update(root, row(vec![Widget::from(replacement)]))
        .unwrap();
    tree.layout(limits).unwrap();
    let child = tree.children(root).unwrap()[0];
    let live = tree.render_id(child).unwrap();
    assert_eq!(old.0.index(), live.0.index());
    assert_ne!(old.0.generation(), live.0.generation());
    assert_eq!(tree.render_needs_layout(live), Some(false));
    assert_eq!(actual_layouts.borrow().len(), 1);
    let geometry = tree.element_bounds(child).unwrap();

    let failure = catch_unwind(AssertUnwindSafe(|| {
        tree.mark_render_dirty(old, DirtyFlags::LAYOUT, true);
    }))
    .unwrap_err();
    let details = failure.downcast::<String>().unwrap();
    assert!(details.contains("[Identity]: dirty propagation render must remain live"));
    assert!(details.contains(&format!("render={:?}", Some(old))));
    assert_eq!(tree.render_needs_layout(live), Some(false));
    tree.layout(limits).unwrap();
    assert_eq!(actual_layouts.borrow().len(), 1);
    assert_eq!(tree.element_bounds(child), Some(geometry));

    tree.mark_render_dirty(live, DirtyFlags::LAYOUT, true);
    assert_eq!(tree.render_needs_layout(live), Some(true));
    tree.layout(limits).unwrap();
    assert_eq!(actual_layouts.borrow().len(), 2);
    assert_eq!(tree.element_bounds(child), Some(geometry));
}

#[test]
fn marking_the_parent_or_child_dirty_only_runs_the_necessary_layout() {
    let builds = Rc::new(Cell::new(0));
    let layouts = Rc::new(RefCell::new(Vec::new()));
    let child = Widget::from(CustomSingleChildLayout::without_child(LayoutProbe(
        layouts.clone(),
    )))
    .with_key("tracked child");
    let scene = |side| {
        let builder = LayoutBuilder::new({
            let builds = builds.clone();
            let child = child.clone();
            move |_, _| {
                builds.set(builds.get() + 1);
                child.clone()
            }
        });
        Center::new(SizedBox::square(side).child(Widget::from(builder).with_key("layout builder")))
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(10.)).unwrap();
    let surface = Constraints::tight(Size::new(800., 600.));
    let small = Constraints::tight(Size::new(10., 10.));
    let large = Constraints::tight(Size::new(20., 20.));
    tree.layout(surface).unwrap();
    let builder = tree.element_with_key(&"layout builder".into()).unwrap();
    let leaf = tree.element_with_key(&"tracked child".into()).unwrap();
    let builder_render = tree.render_id(builder).unwrap();
    let leaf_render = tree.render_id(leaf).unwrap();
    assert_eq!(builds.get(), 1);
    assert_eq!(*layouts.borrow(), [small]);
    assert_eq!(tree.element_layout_size(leaf), Some(Size::new(10., 10.)));

    // A real dirtied LayoutBuilder at equal constraints can reuse its
    // descriptor and its child's cached layout.
    tree.mark_render_dirty(builder_render, DirtyFlags::LAYOUT, true);
    tree.layout(surface).unwrap();
    assert_eq!(builds.get(), 1);
    assert_eq!(*layouts.borrow(), [small]);

    // Updating the builder invokes its new callback, but the generated
    // child and its constraints are unchanged.
    tree.update(root, scene(10.)).unwrap();
    tree.layout(surface).unwrap();
    assert_eq!(builds.get(), 2);
    assert_eq!(*layouts.borrow(), [small]);

    // A dirty leaf has real layout work at the same constraints without
    // asking the layout builder for another descriptor.
    tree.mark_render_dirty(leaf_render, DirtyFlags::LAYOUT, true);
    tree.layout(surface).unwrap();
    assert_eq!(builds.get(), 2);
    assert_eq!(*layouts.borrow(), [small, small]);
    assert_eq!(tree.element_layout_size(leaf), Some(Size::new(10., 10.)));

    tree.update(root, scene(20.)).unwrap();
    tree.layout(surface).unwrap();
    assert_eq!(builds.get(), 3);
    assert_eq!(*layouts.borrow(), [small, small, large]);
    assert_eq!(tree.element_with_key(&"tracked child".into()), Some(leaf));
    assert_eq!(tree.render_id(leaf), Some(leaf_render));
    assert_eq!(tree.element_layout_size(leaf), Some(Size::new(20., 20.)));
    tree.verify_invariants().unwrap();
}
