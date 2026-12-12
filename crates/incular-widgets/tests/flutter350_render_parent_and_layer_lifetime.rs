//! Pinned Flutter render-object parenting and composited picture lifetimes.

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Canvas, DisplayList, LayerId, LayerKind, PaintCommand};
use incular_widgets::{
    BoxDecoration, ConstrainedBox, CustomPaint, CustomPainter, DecoratedBox, GlobalKey, Padding,
    RepaintBoundary, SizedBox, Stack, StackFit, Widget,
    internal::{Key, WidgetTree},
};

const OLD_PARENT: Key = Key::Value(3901);
const NEW_PARENT: Key = Key::Value(3902);
const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

#[test]
fn reparenting_clears_the_previous_parents_local_placement() {
    let key = GlobalKey::new();
    let child =
        Widget::from(DecoratedBox::new(SizedBox::shrink()).decoration(BoxDecoration::default()))
            .with_key(key);
    let scene = |moved| {
        let padded = Padding::new(
            EdgeInsets::all(10.),
            if moved {
                SizedBox::shrink().into()
            } else {
                child.clone()
            },
        );
        let constraints = Constraints::loose(VIEW);
        let flat = if moved {
            ConstrainedBox::new(constraints, child.clone())
        } else {
            ConstrainedBox::empty(constraints)
        };
        Stack::new([
            Widget::from(padded).with_key(OLD_PARENT),
            Widget::from(flat).with_key(NEW_PARENT),
        ])
        .fit(StackFit::Expand)
        .into()
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let child = tree.element_with_key(&Key::from(key)).unwrap();
    let render = tree.render_id(child).unwrap();
    let old = tree
        .element_address(tree.element_with_key(&OLD_PARENT).unwrap())
        .unwrap();
    let new = tree
        .element_address(tree.element_with_key(&NEW_PARENT).unwrap())
        .unwrap();
    assert_eq!(
        tree.element_transform_to(child, Some(old))
            .unwrap()
            .translation_offset(),
        Offset::new(10., 10.)
    );
    assert_eq!(tree.render_size(render), Some(Size::new(780., 580.)));

    tree.update(root, scene(true)).unwrap();
    assert_eq!(tree.element_with_key(&Key::from(key)), Some(child));
    assert_eq!(tree.render_id(child), Some(render));
    assert_eq!(
        tree.element_transform_to(child, Some(new))
            .unwrap()
            .translation_offset(),
        Offset::ZERO,
        "placement belongs to the old parent and must not move with the retained render"
    );
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(tree.render_size(render), Some(VIEW));
    assert_eq!(tree.element_bounds(child).unwrap().origin, Offset::ZERO);
}

#[derive(Clone, PartialEq)]
struct Solid(Color);

impl CustomPainter for Solid {
    fn paint(&self, size: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        canvas.rect(Rect::from_origin_size(Offset::ZERO, size), self.0);
        canvas.finish()
    }

    fn should_repaint(&self, previous: &Self) -> bool {
        self != previous
    }
}

fn layer_branch(tree: &WidgetTree, root: LayerId) -> Vec<LayerId> {
    let mut layers = Vec::new();
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        let (_, children) = tree.compositor_layers().layer(id).unwrap();
        pending.extend(children.iter().rev());
        layers.push(id);
    }
    layers
}

#[test]
fn disposing_interleaved_paint_retires_both_pictures_and_the_boundary_layers() {
    let outer_key = Key::Value(4561);
    let inner_key = Key::Value(4562);
    let paint_key = Key::Value(4563);
    let background = Color::rgba(200, 0, 0, 255);
    let middle = Color::rgba(0, 200, 0, 255);
    let foreground = Color::rgba(0, 0, 200, 255);
    let scene = || {
        let nested = Widget::from(RepaintBoundary::new(Widget::box_(VIEW, middle)))
            .with_key(inner_key.clone());
        let painter = Widget::from(
            CustomPaint::from_painter(VIEW, Solid(background))
                .foreground_painter(Solid(foreground))
                .child(nested),
        )
        .with_key(paint_key.clone());
        Stack::new([Widget::from(RepaintBoundary::new(painter)).with_key(outer_key.clone())])
            .fit(StackFit::Expand)
            .into()
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene()).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let draw = tree.paint();
    let colors: Vec<_> = draw
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(colors, [background, middle, foreground]);

    let outer = tree.element_with_key(&outer_key).unwrap();
    let inner = tree.element_with_key(&inner_key).unwrap();
    let painter = tree.element_with_key(&paint_key).unwrap();
    let old_renders = [outer, inner, painter].map(|id| tree.render_id(id).unwrap());
    let outer_layer = tree.render_compositing_layer(outer).unwrap();
    let inner_layer = tree.render_compositing_layer(inner).unwrap();
    let old_layers = layer_branch(&tree, outer_layer);
    assert!(old_layers.contains(&inner_layer));
    let pictures = old_layers
        .iter()
        .filter(|&&layer| {
            matches!(
                tree.compositor_layers().layer(layer),
                Some((LayerKind::Picture { display_list, .. }, _)) if !display_list.expanded().commands().is_empty()
            )
        })
        .count();
    assert_eq!(pictures, 3);

    tree.update(
        root,
        Stack::new(Vec::<Widget>::new())
            .fit(StackFit::Expand)
            .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert!(tree.paint().expanded().commands().is_empty());
    assert!(tree.render_compositing_layer(outer).is_none());
    assert!(tree.render_compositing_layer(inner).is_none());
    for render in old_renders {
        assert!(tree.render_object_kind(render).is_none());
    }
    for &layer in &old_layers {
        assert!(tree.compositor_layers().layer(layer).is_none());
    }

    tree.update(root, scene()).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert_eq!(tree.paint(), draw);
    let replacement = tree.element_with_key(&outer_key).unwrap();
    let replacement_layer = tree.render_compositing_layer(replacement).unwrap();
    for layer in layer_branch(&tree, replacement_layer) {
        assert!(
            !old_layers.contains(&layer),
            "retired layer handles must stay stale"
        );
    }
}
