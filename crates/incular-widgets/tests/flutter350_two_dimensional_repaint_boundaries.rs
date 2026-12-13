use std::{cell::Cell, rc::Rc};

use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_rendering::{LayerKind, PaintCommand};
use incular_scroll::ScrollController;
use incular_widgets::{
    GlobalKey, TwoDimensionalChildDelegate, TwoDimensionalViewport, Widget, internal::WidgetTree,
};

const VIEW: Size = Size {
    width: 80.0,
    height: 60.0,
};

fn viewport(
    delegate: TwoDimensionalChildDelegate<Widget>,
    horizontal: &ScrollController,
    vertical: &ScrollController,
    clip: Clip,
) -> Widget {
    let mut viewport =
        TwoDimensionalViewport::new(delegate, horizontal.clone(), vertical.clone(), 60.0, 80.0);
    viewport.set_clip_behavior(clip);
    viewport.into()
}

fn frame(tree: &mut WidgetTree) -> incular_rendering::DisplayList {
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    tree.try_paint().unwrap()
}

#[test]
fn builder_default_allocates_one_live_layer_per_cell_and_opt_out_does_not() {
    let key = GlobalKey::new();
    let builds = Rc::new(Cell::new(0));
    let builder = TwoDimensionalChildDelegate::new(1, 1, {
        let builds = builds.clone();
        move |_| {
            builds.set(builds.get() + 1);
            Some(Widget::box_(VIEW, Color::WHITE).with_key(key))
        }
    });
    let h = ScrollController::new();
    let v = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(viewport(builder.clone(), &h, &v, Clip::HardEdge))
        .unwrap();
    let display = frame(&mut tree);
    let child = tree.element_with_key(&key.into()).unwrap();
    let boundary = tree.parent(child).unwrap();
    assert_eq!(tree.children(root).unwrap(), &[boundary]);
    let layer = tree.render_compositing_layer(boundary).unwrap();
    assert!(
        matches!(tree.compositor_layers().layer(layer), Some((LayerKind::Transform { transform, sampling: None }, _)) if transform.is_translation())
    );
    assert!(tree.render_compositing_layer(child).is_none());
    assert!(display.expanded().commands().iter().any(|command| {
        matches!(
            command,
            PaintCommand::Rect {
                color: Color::WHITE,
                ..
            }
        )
    }));
    assert_eq!(builds.get(), 1);

    tree.update(root, viewport(builder.clone(), &h, &v, Clip::AntiAlias))
        .unwrap();
    let _ = frame(&mut tree);
    assert_eq!(tree.children(root).unwrap(), &[boundary]);
    assert_eq!(tree.render_compositing_layer(boundary), Some(layer));
    assert_eq!(builds.get(), 1);

    tree.update(
        root,
        viewport(
            builder.add_repaint_boundaries(false),
            &h,
            &v,
            Clip::AntiAlias,
        ),
    )
    .unwrap();
    let _ = frame(&mut tree);
    let child = tree.element_with_key(&key.into()).unwrap();
    assert_eq!(tree.children(root).unwrap(), &[child]);
    assert!(tree.render_compositing_layer(child).is_none());
    assert!(tree.compositor_layers().layer(layer).is_none());
    assert!(tree.hit_test(Offset::new(40.0, 30.0)).is_some());
}

#[test]
fn eager_list_default_and_opt_out_contribute_exactly_one_cell_boundary() {
    for enabled in [true, false] {
        let key = GlobalKey::new();
        let list = TwoDimensionalChildDelegate::from_rows(vec![vec![
            Widget::box_(VIEW, Color::WHITE).with_key(key),
        ]]);
        let list = if enabled {
            list
        } else {
            list.add_repaint_boundaries(false)
        };
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(viewport(
                list,
                &ScrollController::new(),
                &ScrollController::new(),
                Clip::HardEdge,
            ))
            .unwrap();
        let _ = frame(&mut tree);
        let cell = tree.children(root).unwrap()[0];
        let child = tree.element_with_key(&key.into()).unwrap();
        assert_eq!(tree.render_compositing_layer(cell).is_some(), enabled);
        assert!(tree.render_compositing_layer(child).is_none());
        if enabled {
            assert_eq!(tree.children(cell).unwrap(), &[child]);
        } else {
            assert_eq!(cell, child);
        }
    }
}

#[test]
fn isolation_keeps_retained_local_key_moves_between_grid_slots() {
    let local_key = 41_u64;
    let delegate = |column| {
        TwoDimensionalChildDelegate::new(1, 2, move |cell| {
            let leaf = Widget::box_(VIEW, Color::WHITE);
            Some(if cell.x_index == column {
                leaf.with_key(local_key)
            } else {
                leaf
            })
        })
    };
    let h = ScrollController::new();
    let v = ScrollController::new();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(viewport(delegate(0), &h, &v, Clip::HardEdge))
        .unwrap();
    tree.layout(Constraints::tight(Size::new(160.0, 60.0)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.try_paint().unwrap();
    let boundary = tree.children(root).unwrap()[0];
    let child = tree.children(boundary).unwrap()[0];
    let layer = tree.render_compositing_layer(boundary).unwrap();

    tree.update(root, viewport(delegate(1), &h, &v, Clip::HardEdge))
        .unwrap();
    tree.layout(Constraints::tight(Size::new(160.0, 60.0)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.try_paint().unwrap();
    assert_eq!(tree.children(root).unwrap()[1], boundary);
    assert_eq!(tree.children(boundary).unwrap(), &[child]);
    assert_eq!(tree.render_compositing_layer(boundary), Some(layer));
    assert_eq!(
        tree.element_bounds(child).unwrap().origin,
        Offset::new(80.0, 0.0)
    );
}
