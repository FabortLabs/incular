//! Dirty work while a real retained render subtree is between parents.

use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Canvas, DisplayList};
use incular_widgets::{
    Center, CustomPaint, CustomPainter, RepaintBoundary, Semantics, SizedBox, Stack, StackFit,
    Widget,
    internal::{ElementId, GlobalKey, Key, WidgetTree},
};

struct PaintCounter(Rc<Cell<u32>>);

impl CustomPainter for PaintCounter {
    fn paint(&self, size: Size) -> DisplayList {
        self.0.set(self.0.get() + 1);
        let mut canvas = Canvas::default();
        canvas.rect(Rect::from_origin_size(Offset::ZERO, size), Color::WHITE);
        canvas.finish()
    }
    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

fn dimensions(width: f32, height: f32) -> Widget {
    SizedBox::from_size(Size::new(width, height))
        .child(Semantics::new(SizedBox::new()).label("Hello there foo"))
        .into()
}

struct Fixture {
    tree: WidgetTree,
    key: GlobalKey,
    painter: Rc<Cell<u32>>,
    rendered: ElementId,
}

impl Fixture {
    fn subtree(key: GlobalKey, painter: &Rc<Cell<u32>>, width: f32, height: f32) -> Widget {
        let size = Widget::from(RepaintBoundary::new(dimensions(width, height))).with_key("size");
        let paint = Widget::from(CustomPaint::from_painter(
            Size::new(width, height),
            PaintCounter(Rc::clone(painter)),
        ))
        .with_key("paint");
        Widget::from(RepaintBoundary::new(Stack::new([paint, size]))).with_key(key)
    }

    fn new() -> Self {
        let key = GlobalKey::new();
        let painter = Rc::new(Cell::new(0));
        let mut tree = WidgetTree::new();
        tree.mount(
            Stack::new([
                Widget::from(Center::new(Self::subtree(key, &painter, 20., 20.))).with_key("from"),
                Widget::from(Center::empty()).with_key("to"),
            ])
            .fit(StackFit::Expand)
            .into(),
        )
        .unwrap();
        let rendered = tree.element_with_key(&Key::from(key)).unwrap();
        let mut fixture = Self {
            tree,
            key,
            painter,
            rendered,
        };
        fixture.flush();
        fixture
    }

    fn lookup(&self, key: &'static str) -> ElementId {
        self.tree.element_with_key(&Key::from(key)).unwrap()
    }

    fn detach(&mut self) {
        let from = self.lookup("from");
        self.tree
            .update(from, Widget::from(Center::empty()).with_key("from"))
            .unwrap();
        assert!(self.tree.awaiting_global_reattachment(self.rendered));
    }

    fn attach(&mut self, width: f32, height: f32) {
        let to = self.lookup("to");
        let render = self.tree.render_id(self.rendered).unwrap();
        let moved = Self::subtree(self.key, &self.painter, width, height);
        self.tree
            .update(to, Widget::from(Center::new(moved)).with_key("to"))
            .unwrap();
        assert!(!self.tree.awaiting_global_reattachment(self.rendered));
        assert_eq!(self.tree.render_id(self.rendered), Some(render));
    }

    fn flush(&mut self) {
        self.tree
            .layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let _ = self.tree.paint();
        self.tree.update_semantics();
    }
}

#[test]
fn a_parked_render_takes_changed_constraints_on_reattachment() {
    let mut harness = Fixture::new();
    let measured = harness.lookup("size");
    let render = harness.tree.render_id(measured).unwrap();
    assert_eq!(
        harness.tree.element_bounds(measured).unwrap().size,
        Size::new(20., 20.)
    );
    harness.detach();
    let inner = harness.tree.children(measured).unwrap()[0];
    harness.tree.update(inner, dimensions(5., 5.)).unwrap();
    assert_eq!(harness.tree.render_needs_layout(render), Some(true));

    harness.attach(5., 5.);
    harness.flush();
    assert_eq!(harness.tree.render_id(measured), Some(render));
    assert_eq!(
        harness.tree.element_bounds(measured).unwrap().size,
        Size::new(5., 5.)
    );
    assert_eq!(harness.tree.render_needs_layout(render), Some(false));
}

#[test]
fn a_parked_paint_mark_reaches_the_same_render_after_reattachment() {
    let mut harness = Fixture::new();
    let paints = harness.painter.get();
    assert!(paints > 0);
    let paint = harness.lookup("paint");
    let render = harness.tree.render_id(paint).unwrap();
    harness.detach();
    harness.tree.mark_paint(paint).unwrap();
    assert_eq!(harness.painter.get(), paints);
    assert_eq!(harness.tree.render_needs_paint(render), Some(true));

    harness.attach(20., 20.);
    harness.flush();
    assert_eq!(harness.tree.render_id(paint), Some(render));
    assert_eq!(harness.painter.get(), paints + 1);
    assert_eq!(harness.tree.render_needs_paint(render), Some(false));
}

#[test]
fn reattaching_at_the_same_semantic_geometry_does_not_republish() {
    let mut harness = Fixture::new();
    let before = harness.tree.semantics().revision();
    let node = harness
        .tree
        .semantics()
        .root()
        .expect("published semantic label");
    harness.detach();
    assert_eq!(harness.tree.semantics().revision(), before);
    harness.attach(20., 20.);
    harness.flush();
    assert_eq!(harness.tree.semantics().root(), Some(node));
    assert_eq!(harness.tree.semantics().revision(), before);
}

#[test]
fn dirty_parked_geometry_publishes_changed_semantic_bounds_on_reattachment() {
    let mut harness = Fixture::new();
    let before = harness.tree.semantics().revision();
    let node = harness
        .tree
        .semantics()
        .root()
        .expect("published semantic label");
    let measured = harness.lookup("size");
    harness.detach();
    let inner = harness.tree.children(measured).unwrap()[0];
    harness.tree.update(inner, dimensions(30., 20.)).unwrap();
    assert_eq!(harness.tree.semantics().revision(), before);

    harness.attach(30., 20.);
    harness.flush();
    assert_eq!(harness.tree.semantics().root(), Some(node));
    let after = harness.tree.semantics().revision();
    assert!(after > before);
    let node = harness
        .tree
        .semantics()
        .node(node)
        .expect("same semantic node");
    assert_eq!(node.bounds.size, Size::new(30., 20.));
    harness.flush();
    assert_eq!(harness.tree.semantics().revision(), after);
}
