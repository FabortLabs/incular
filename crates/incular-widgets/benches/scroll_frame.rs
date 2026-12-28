//! One frame of scrolling a long lazy list: the offset moves, layout
//! materializes the rows that enter the cache window, the compositor follows
//! the new offset and the scene is painted.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::internal::{ScrollController, Sliver, WidgetTree};
use incular_widgets::{
    CustomScrollView, Directionality, Padding, SliverList, Text, TextDirection, Widget,
};
use std::time::Instant;

const ITEMS: usize = 100_000;

fn list_tree(viewport: Size) -> (WidgetTree, ScrollController) {
    let controller = ScrollController::new();
    let slivers: Vec<Box<dyn Sliver>> = vec![Box::new(SliverList::builder(ITEMS, |index| {
        Widget::from(Padding::all(
            8.,
            Text::new(format!("a moderately long row label number {index}")),
        ))
    }))];
    let list: Widget = CustomScrollView::new(slivers)
        .controller(controller.clone())
        .into();
    let mut tree = WidgetTree::default();
    tree.mount(Directionality::new(TextDirection::Ltr, list).into())
        .unwrap();
    frame(&mut tree, viewport);
    (tree, controller)
}

fn frame(tree: &mut WidgetTree, viewport: Size) {
    tree.layout(Constraints::tight(viewport)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    std::hint::black_box(tree.paint());
}

fn bench(c: &mut Criterion) {
    let viewport = Size::new(600., 800.);
    let mut group = c.benchmark_group("scroll_frame");
    // A few pixels move the retained rows; a row height or more also
    // materializes new rows; a page replaces every visible row.
    for (name, step) in [("step_3px", 3.), ("step_40px", 40.), ("step_page", 800.)] {
        let (mut tree, controller) = list_tree(viewport);
        let limit = controller.max_offset().max(1.) * 0.5;
        let mut offset = 0_f32;
        let mut direction = 1_f32;
        group.bench_function(name, |b| {
            b.iter(|| {
                // Sweep back and forth so the list never runs out.
                if offset + direction * step > limit || offset + direction * step < 0. {
                    direction = -direction;
                }
                offset += direction * step;
                controller.jump_to(offset);
                frame(&mut tree, viewport);
            })
        });
    }
    // One dropped row, then layout of a phone-sized viewport. Alternate
    // directions to restore the same pair of orders without rebuilding.
    for (count, distance, fixed) in [
        (16, 3, false),
        (1024, 3, false),
        (10_000, 3, false),
        (10_000, 9_999, false),
        (10_000, 3, true),
    ] {
        use incular_core::Color;
        use incular_widgets::{SliverReorderController, SliverReorderableList};

        let controller = SliverReorderController::new(count);
        let mut rows = SliverReorderableList::new(count, |item| {
            Widget::box_(Size::new(224., 28. + (item % 5) as f32), Color::BLACK)
                .with_key(item as u64)
        })
        .controller(controller.clone());
        if fixed {
            rows = rows.item_extent(30.);
        }
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(CustomScrollView::new(vec![Box::new(rows) as Box<dyn Sliver>]).into())
            .unwrap();
        let view = Constraints::tight(Size::new(240., 320.));
        tree.layout(view).unwrap();
        let second = tree.children(root).unwrap()[1];
        assert!(controller.move_item(0, distance));
        tree.layout(view).unwrap();
        assert_eq!(tree.children(root).unwrap()[0], second);
        let (mut from, mut to) = (distance, 0);
        let kind = if fixed { "fixed" } else { "measured" };
        group.bench_function(format!("reorder_{kind}_{count}/move_{distance}"), |b| {
            b.iter(|| {
                assert!(controller.move_item(from, to));
                std::mem::swap(&mut from, &mut to);
                std::hint::black_box(tree.layout(view).unwrap())
            })
        });
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
