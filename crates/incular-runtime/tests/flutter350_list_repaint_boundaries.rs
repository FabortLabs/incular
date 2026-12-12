//! Real paint invalidation and retained child ownership in mounted ListViews.
use std::{cell::Cell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Canvas, DisplayList, LayerKind, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    CustomPaint, CustomPainter, Directionality, ListView, ScrollController,
    SliverChildListDelegate, Widget, internal::GlobalKey,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const ROW: Size = Size {
    width: 800.,
    height: 100.,
};

struct CountingPainter(Rc<Cell<usize>>, Color);

impl CustomPainter for CountingPainter {
    fn paint(&self, size: Size) -> DisplayList {
        self.0.set(self.0.get() + 1);
        let mut canvas = Canvas::default();
        canvas.rect(Rect::from_origin_size(Offset::ZERO, size), self.1);
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.1 != old.1
    }
}

fn row(key: GlobalKey, count: &Rc<Cell<usize>>, color: Color) -> Widget {
    Widget::from(CustomPaint::from_painter(
        ROW,
        CountingPainter(count.clone(), color),
    ))
    .with_key(key)
}

fn scene(list: ListView) -> Widget {
    Directionality::new(TextDirection::Ltr, list).into()
}

fn frame(runtime: &mut Runtime) -> DisplayList {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap().0
}

#[test]
fn grid_tile_boundaries_follow_the_builtin_option_and_custom_delegate() {
    use incular_widgets::{GridView, SliverChildBuilderDelegate, SliverGridDelegate};

    for (kind, policy, expect_layers) in [
        ("builder", None, false),
        ("builder", Some(true), true),
        ("builder", Some(false), false),
        ("count", Some(true), true),
        ("custom", Some(true), true),
        ("custom", Some(false), false),
    ] {
        let keys = [GlobalKey::new(), GlobalKey::new()];
        let counters = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
        let build = {
            let counters = counters.clone();
            move |index: usize| row(keys[index], &counters[index], Color::WHITE)
        };
        let delegate = SliverGridDelegate::fixed_cross_axis_count(2);
        let grid = match (kind, policy) {
            ("count", Some(enabled)) => {
                GridView::count(2, (0..2).map(build)).add_repaint_boundaries(enabled)
            }
            ("custom", Some(enabled)) => GridView::custom(
                delegate,
                SliverChildBuilderDelegate::new(move |index| Some(build(index)))
                    .child_count(2)
                    .add_repaint_boundaries(enabled),
            )
            .add_repaint_boundaries(!enabled),
            (_, Some(enabled)) => {
                GridView::builder(2, delegate, build).add_repaint_boundaries(enabled)
            }
            (_, None) => GridView::builder(2, delegate, build),
        }
        .main_axis_extent(100.);
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, grid).into()).unwrap();
        frame(&mut runtime);
        assert_eq!(counters.each_ref().map(|count| count.get()), [1, 1]);
        let tree = runtime.tree();
        let tiles = keys.map(|key| tree.element_with_key(&key.into()).unwrap());
        let owners = tiles.map(|tile| tree.parent(tile).unwrap());
        let layers = owners.map(|owner| tree.render_compositing_layer(owner));
        assert_eq!(layers.map(|layer| layer.is_some()), [expect_layers; 2]);
        if expect_layers {
            assert_ne!(layers[0], layers[1]);
        }
        assert_eq!(
            tiles.map(|tile| tree.element_bounds(tile).unwrap().origin.x),
            [0., 400.]
        );

        runtime.tree_mut().mark_paint(tiles[0]).unwrap();
        frame(&mut runtime);
        assert_eq!(counters.each_ref().map(|count| count.get()), [2, 1]);
        assert_eq!(
            owners.map(|owner| runtime.tree().render_compositing_layer(owner)),
            layers
        );
    }
}

#[test]
fn opt_in_repaints_one_builder_row_without_repainting_its_sibling() {
    let keys = [GlobalKey::new(), GlobalKey::new()];
    let counters = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
    let colors = [Color::WHITE, Color::BLACK];
    let mut runtime = Runtime::new(scene(
        ListView::builder(2, {
            let counters = counters.clone();
            move |index| row(keys[index], &counters[index], colors[index])
        })
        .item_extent(100.)
        .add_repaint_boundaries(true),
    ))
    .unwrap();
    frame(&mut runtime);

    let tree = runtime.tree();
    let rows = keys.map(|key| tree.element_with_key(&key.into()).expect("original row"));
    let owners = rows.map(|element| tree.parent(element).expect("row boundary"));
    let layers = owners.map(|owner| tree.render_compositing_layer(owner).expect("owned layer"));
    assert_ne!(owners[0], owners[1]);
    assert_ne!(layers[0], layers[1]);
    for layer in layers {
        assert!(matches!(
            tree.compositor_layers().layer(layer),
            Some((LayerKind::Transform { transform, sampling: None }, _)) if transform.is_translation()
        ));
    }
    assert_eq!(counters.each_ref().map(|count| count.get()), [1, 1]);

    runtime.tree_mut().mark_paint(rows[0]).unwrap();
    let painted = frame(&mut runtime);
    assert_eq!(counters.each_ref().map(|count| count.get()), [2, 1]);
    for (index, owner) in owners.into_iter().enumerate() {
        assert_eq!(
            runtime.tree().render_compositing_layer(owner),
            Some(layers[index])
        );
        assert!(painted.expanded().commands().iter().any(|command| matches!(
            command, PaintCommand::Rect { rect, color, .. } if rect.size == ROW && *color == colors[index]
        )));
    }
}

#[test]
fn static_reorder_keeps_keyed_children_and_their_layers() {
    let keys = [GlobalKey::new(), GlobalKey::new(), GlobalKey::new()];
    let count = Rc::new(Cell::new(0));
    let controller = ScrollController::new();
    let build = |order: [usize; 3]| {
        scene(
            ListView::typed_builder()
                .children(order.map(|index| row(keys[index], &count, Color::WHITE)))
                .controller(controller.clone())
                .add_repaint_boundaries(true)
                .build()
                .item_extent(100.),
        )
    };
    let mut runtime = Runtime::new(build([0, 1, 2])).unwrap();
    frame(&mut runtime);
    let rows = keys.map(|key| runtime.tree().element_with_key(&key.into()).unwrap());
    let owners = rows.map(|row| runtime.tree().parent(row).unwrap());
    let layers = owners.map(|owner| runtime.tree().render_compositing_layer(owner).unwrap());

    runtime
        .schedule_update(runtime.tree().root().unwrap(), build([2, 0, 1]))
        .unwrap();
    frame(&mut runtime);

    for (new_index, old_index) in [2, 0, 1].into_iter().enumerate() {
        let tree = runtime.tree();
        let actual = tree.element_with_key(&keys[old_index].into()).unwrap();
        assert_eq!(actual, rows[old_index]);
        assert_eq!(tree.parent(actual), Some(owners[old_index]));
        assert_eq!(
            tree.render_compositing_layer(owners[old_index]),
            Some(layers[old_index])
        );
        assert_eq!(
            tree.element_bounds(actual).unwrap().origin.y,
            new_index as f32 * 100.
        );
    }
    assert_eq!(controller.metrics().max_scroll_extent, 0.);
}

#[test]
fn nullable_separated_list_wraps_built_slots_but_not_the_missing_item() {
    let keys = [GlobalKey::new(), GlobalKey::new(), GlobalKey::new()];
    let count = Rc::new(Cell::new(0));
    let mut runtime = Runtime::new(scene(
        ListView::separated(
            4,
            {
                let count = count.clone();
                move |index| (index < 2).then(|| row(keys[index], &count, Color::WHITE))
            },
            move |index| {
                if index == 0 {
                    row(keys[2], &count, Color::BLACK)
                } else {
                    Widget::from(incular_widgets::SizedBox::from_size(ROW))
                }
            },
        )
        .item_extent(100.)
        .add_repaint_boundaries(true),
    ))
    .unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    for (key, slot) in keys.into_iter().zip([0, 2, 1]) {
        let child = tree.element_with_key(&key.into()).unwrap();
        let boundary = tree.parent(child).unwrap();
        assert!(tree.render_compositing_layer(boundary).is_some());
        assert_eq!(
            tree.element_bounds(child).unwrap().origin.y,
            slot as f32 * 100.
        );
    }
    // As in Flutter, the separator before the missing item was already built.
    assert_eq!(
        tree.sliver_viewport_diagnostics()
            .unwrap()
            .laid_out_item_indices,
        [0, 1, 2, 3]
    );
}

#[test]
fn custom_delegate_keeps_control_of_its_own_wrapping_policy() {
    let keys = [GlobalKey::new(), GlobalKey::new()];
    let children = keys.map(|key| row(key, &Rc::new(Cell::new(0)), Color::WHITE));
    for add_boundaries in [false, true] {
        let list = ListView::custom(
            SliverChildListDelegate::new(children.clone())
                .add_repaint_boundaries(add_boundaries)
                .add_semantic_indexes(false)
                .add_automatic_keep_alives(false),
        )
        .item_extent(100.)
        .add_repaint_boundaries(!add_boundaries);
        let mut runtime = Runtime::new(scene(list)).unwrap();
        frame(&mut runtime);
        let tree = runtime.tree();
        let parents = keys.map(|key| {
            let child = tree.element_with_key(&key.into()).unwrap();
            tree.parent(child).unwrap()
        });
        assert_eq!(parents[0] != parents[1], add_boundaries);
        if add_boundaries {
            assert!(
                parents
                    .iter()
                    .all(|parent| tree.render_compositing_layer(*parent).is_some())
            );
        }
    }
}
