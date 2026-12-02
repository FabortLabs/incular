use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;

use super::{DirtyFlags, WidgetTree};
use crate::{
    Center, CustomSingleChildLayout, LayoutBuilder, SingleChildLayoutDelegate, SizedBox, Widget,
};

struct LayoutProbe(Rc<RefCell<Vec<Constraints>>>);

impl SingleChildLayoutDelegate for LayoutProbe {
    fn get_size(&self, constraints: Constraints) -> Size {
        self.0.borrow_mut().push(constraints);
        constraints.biggest()
    }

    fn should_relayout(&self, old: &Self) -> bool {
        !Rc::ptr_eq(&self.0, &old.0)
    }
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
