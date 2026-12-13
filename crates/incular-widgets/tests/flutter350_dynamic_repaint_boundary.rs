use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Canvas, DisplayList, LayerKind};
use incular_widgets::{
    CustomPaint, CustomPainter, RepaintBoundary, Widget,
    internal::{ElementId, Key, WidgetTree},
};

const BOUNDARY: Key = Key::Value(681);
const COUNTER: Key = Key::Value(682);

#[derive(Clone)]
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

struct Scene {
    tree: WidgetTree,
    root: ElementId,
    boundary: ElementId,
    child: ElementId,
    outside: Rc<Cell<u32>>,
    inside: Rc<Cell<u32>>,
}

fn widget(outside: &Rc<Cell<u32>>, inside: &Rc<Cell<u32>>, enabled: bool) -> Widget {
    let content = Widget::from(CustomPaint::from_painter_filling(PaintCounter(
        inside.clone(),
    )))
    .with_key(COUNTER);
    let boundary = Widget::from(RepaintBoundary::new(content).enabled(enabled)).with_key(BOUNDARY);
    CustomPaint::from_painter_filling(PaintCounter(outside.clone()))
        .child(boundary)
        .into()
}

impl Scene {
    fn new(enabled: bool) -> Self {
        let mut tree = WidgetTree::new();
        let outside = Rc::new(Cell::new(0));
        let inside = Rc::new(Cell::new(0));
        let root = tree.mount(widget(&outside, &inside, enabled)).unwrap();
        tree.layout(Constraints::tight(Size::new(10., 10.)))
            .unwrap();
        let boundary = tree.element_with_key(&BOUNDARY).unwrap();
        let child = tree.element_with_key(&COUNTER).unwrap();
        Self {
            tree,
            root,
            boundary,
            child,
            outside,
            inside,
        }
    }

    fn update(&mut self, enabled: bool) {
        self.tree
            .update(self.root, widget(&self.outside, &self.inside, enabled))
            .unwrap();
        assert_eq!(self.tree.element_with_key(&BOUNDARY), Some(self.boundary));
        assert_eq!(self.tree.element_with_key(&COUNTER), Some(self.child));
    }

    fn paint(&mut self) -> DisplayList {
        self.tree
            .layout(Constraints::tight(Size::new(10., 10.)))
            .unwrap();
        self.tree.try_paint().unwrap()
    }

    fn counts(&self) -> (u32, u32) {
        (self.outside.get(), self.inside.get())
    }
}

#[test]
fn adopting_and_retiring_a_boundary_repaints_but_refreshing_the_live_layer_does_not() {
    let mut scene = Scene::new(false);
    let render = scene.tree.render_id(scene.boundary).unwrap();
    let retained_child = scene.tree.render_id(scene.child).unwrap();
    let visual = scene.paint();
    let layouts = scene.tree.diagnostics().layouts;
    assert_eq!(scene.counts(), (1, 1));
    assert!(
        scene
            .tree
            .render_compositing_layer(scene.boundary)
            .is_none()
    );

    scene.update(true);
    scene
        .tree
        .mark_composited_layer_update(scene.boundary)
        .unwrap();
    assert_eq!(scene.paint(), visual);
    assert_eq!(scene.counts(), (2, 2));
    let layer = scene.tree.render_compositing_layer(scene.boundary).unwrap();
    assert!(matches!(
        scene.tree.compositor_layers().layer(layer),
        Some((LayerKind::Transform { .. }, _))
    ));

    scene
        .tree
        .mark_composited_layer_update(scene.boundary)
        .unwrap();
    assert_eq!(scene.tree.render_needs_paint(render), Some(false));
    assert_eq!(
        scene.tree.render_needs_composited_layer_update(render),
        Some(true)
    );
    assert_eq!(scene.paint(), visual);
    assert_eq!(
        scene.tree.render_needs_composited_layer_update(render),
        Some(false)
    );
    assert_eq!(scene.counts(), (2, 2));
    assert_eq!(
        scene.tree.render_compositing_layer(scene.boundary),
        Some(layer)
    );

    scene.update(false);
    assert_eq!(scene.paint(), visual);
    assert_eq!(scene.counts(), (3, 3));
    assert!(
        scene
            .tree
            .render_compositing_layer(scene.boundary)
            .is_none()
    );
    assert!(scene.tree.compositor_layers().layer(layer).is_none());
    assert_eq!(scene.tree.render_id(scene.boundary), Some(render));
    assert_eq!(scene.tree.render_id(scene.child), Some(retained_child));

    scene
        .tree
        .mark_composited_layer_update(scene.boundary)
        .unwrap();
    assert_eq!(scene.tree.render_needs_paint(render), Some(true));
    assert_eq!(
        scene.tree.render_needs_composited_layer_update(render),
        Some(true)
    );
    assert_eq!(scene.paint(), visual);
    assert_eq!(scene.counts(), (4, 4));
    assert_eq!(scene.tree.diagnostics().layouts, layouts);
    assert_eq!(
        scene.tree.render_needs_composited_layer_update(render),
        Some(false)
    );
}

#[test]
fn removal_settles_dirty_paint_and_composition_requests_in_each_order() {
    for order in 0..4 {
        let mut scene = Scene::new(true);
        let visual = scene.paint();
        let old_layer = scene.tree.render_compositing_layer(scene.boundary).unwrap();
        let render = scene.tree.render_id(scene.boundary).unwrap();
        match order {
            0 => {
                scene.tree.mark_paint(scene.boundary).unwrap();
                scene.update(false);
            }
            1 => {
                scene.update(false);
                scene.tree.mark_paint(scene.boundary).unwrap();
            }
            2 => {
                scene
                    .tree
                    .mark_composited_layer_update(scene.boundary)
                    .unwrap();
                scene.update(false);
            }
            _ => {
                scene
                    .tree
                    .mark_composited_layer_update(scene.boundary)
                    .unwrap();
                scene.tree.mark_paint(scene.boundary).unwrap();
                scene.update(false);
            }
        }
        assert_eq!(scene.paint(), visual, "order {order}");
        assert_eq!(scene.counts(), (2, 2), "order {order}");
        assert!(
            scene
                .tree
                .render_compositing_layer(scene.boundary)
                .is_none()
        );
        assert!(scene.tree.compositor_layers().layer(old_layer).is_none());
        assert_eq!(scene.tree.render_needs_paint(render), Some(false));
        assert_eq!(
            scene.tree.render_needs_composited_layer_update(render),
            Some(false)
        );
    }
}

#[test]
fn disabling_a_boundary_then_unmounting_before_a_frame_releases_its_layer() {
    let mut scene = Scene::new(true);
    let _ = scene.paint();
    let old_render = scene.tree.render_id(scene.boundary).unwrap();
    let old_layer = scene.tree.render_compositing_layer(scene.boundary).unwrap();
    scene
        .tree
        .mark_composited_layer_update(scene.boundary)
        .unwrap();

    scene.update(false);
    scene
        .tree
        .update(
            scene.root,
            CustomPaint::from_painter_filling(PaintCounter(scene.outside.clone()))
                .child(incular_widgets::SizedBox::shrink())
                .into(),
        )
        .unwrap();
    let _ = scene.paint();
    assert!(
        scene
            .tree
            .render_compositing_layer(scene.boundary)
            .is_none()
    );
    assert!(scene.tree.compositor_layers().layer(old_layer).is_none());
    assert!(
        scene
            .tree
            .render_needs_composited_layer_update(old_render)
            .is_none()
    );
    assert_eq!(scene.inside.get(), 1);
}
