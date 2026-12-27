//! Pointer hit testing. Every pointer event walks the retained render tree,
//! so its cost is paid at the pointer's report rate, not the frame rate.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_config::Constraints;
use incular_core::{Color, Offset, Size};
use incular_widgets::internal::{Sliver, WidgetTree};
use incular_widgets::{
    Column, CustomScrollView, Directionality, PinnedHeaderSliver, SliverList, Text, TextDirection,
    Widget,
};
use std::time::Instant;

const ROW_HEIGHT: f32 = 20.;

/// A scroll view over a list of `rows` boxes, tall enough to materialize all
/// of them, under a pinned header when `pinned` holds.
fn sliver_tree(rows: usize, pinned: bool) -> WidgetTree {
    let mut slivers: Vec<Box<dyn Sliver>> = Vec::new();
    if pinned {
        slivers.push(Box::new(PinnedHeaderSliver::new(Widget::box_(
            Size::new(100., ROW_HEIGHT),
            Color::WHITE,
        ))));
    }
    slivers.push(Box::new(SliverList::builder(rows, |_| {
        Widget::box_(Size::new(100., ROW_HEIGHT), Color::BLACK)
    })));
    let mut tree = WidgetTree::default();
    tree.mount(CustomScrollView::new(slivers).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(
        100.,
        ROW_HEIGHT * (rows as f32 + 2.),
    )))
    .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    tree
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("hit_test");
    for rows in [100_usize, 2_000] {
        // The pointer rests on the last row: every sibling before it is
        // rejected by its bounds.
        let point = Offset::new(50., ROW_HEIGHT * rows as f32 - 1.);
        for (name, pinned) in [("sliver_viewport", false), ("pinned_sliver_viewport", true)] {
            let tree = sliver_tree(rows, pinned);
            assert!(tree.hit_test(point).is_some(), "the pointer is over a row");
            group.bench_function(format!("{name}_{rows}/target"), |b| {
                b.iter(|| std::hint::black_box(tree.hit_test(std::hint::black_box(point))))
            });
            group.bench_function(format!("{name}_{rows}/pointer"), |b| {
                b.iter(|| std::hint::black_box(tree.pointer_hit_test(std::hint::black_box(point))))
            });
        }
    }

    let rows: Vec<Widget> = (0..10_000)
        .map(|i| Text::new(format!("row {i}")).into())
        .collect();
    let mut tree = WidgetTree::default();
    tree.mount(Directionality::new(TextDirection::Ltr, Column::new(rows)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(600., 400_000.)))
        .unwrap();
    let _ = tree.paint();
    let point = Offset::new(10., 5.);
    group.bench_function("column_10k/pointer", |b| {
        b.iter(|| std::hint::black_box(tree.pointer_hit_test(std::hint::black_box(point))))
    });
    // A moving pointer crosses the entire surface, not just the best/worst
    // sibling. Include small and entirely overlapping controls.
    for (name, count) in [
        ("small", 16),
        ("wrap", 1024),
        ("stack", 1024),
        ("dense", 1024),
        ("list", 1024),
    ] {
        use incular_widgets::{ListBody, Positioned, Stack, Wrap};
        let tile = || Widget::box_(Size::new(10., 10.), Color::BLACK);
        let cells = (0..count).map(|_| tile());
        let widget: Widget = match name {
            "list" => Column::new([ListBody::new(cells)]).into(),
            "stack" => Stack::new((0..count).map(|i| {
                let i = (i * 137) % count;
                Positioned::new(tile())
                    .left((i % 32) as f32 * 10.)
                    .top((i / 32) as f32 * 10.)
            }))
            .into(),
            "dense" => Stack::new(cells).into(),
            _ => Wrap::new(cells).text_direction(TextDirection::Ltr).into(),
        };
        let size = match name {
            "list" => Size::new(10., 10240.),
            "small" => Size::new(40., 40.),
            _ => Size::new(320., 320.),
        };
        let mut tree = WidgetTree::default();
        tree.mount(Directionality::new(TextDirection::Ltr, widget).into())
            .unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        let _ = tree.paint();
        let point = |i: usize| match name {
            "dense" => Offset::new(5., 5.),
            "list" => Offset::new(5., 5. + 10. * i as f32),
            _ => {
                let columns = (size.width / 10.) as usize;
                Offset::new(
                    5. + 10. * (i % columns) as f32,
                    5. + 10. * (i / columns) as f32,
                )
            }
        };
        assert!(tree.pointer_hit_test(point(0)).target().is_some());
        group.bench_function(format!("spatial_{name}_{count}/pointer"), |b| {
            let mut i = 0;
            b.iter(|| {
                i = (i + 37) % count;
                std::hint::black_box(tree.pointer_hit_test(std::hint::black_box(point(i))))
            })
        });
    }
    // Manual overlay entries paint a popup immediately above its owner.
    // A pointer over a later opaque entry can stop on that entry.
    for (count, portals) in [(8, 1), (1024, 0), (1024, 1), (1024, 200)] {
        use incular_config::TransientPresentation;
        use incular_widgets::{OverlayHost, OverlayPortal, Stack};

        let entries = (0..count).map(|i| {
            let anchor = Widget::box_(Size::new(200., 120.), Color::BLACK);
            if i < portals {
                OverlayPortal::new(anchor)
                    .show(true)
                    .presentation(TransientPresentation::Overlay)
                    .overlay_child_layout_builder(|_, _| {
                        Widget::box_(Size::new(200., 120.), Color::WHITE)
                    })
                    .into()
            } else {
                anchor
            }
        });
        let mut tree = WidgetTree::default();
        let host = OverlayHost::with_rendered_bounds(Stack::new(entries));
        tree.mount(Directionality::new(TextDirection::Ltr, host).into())
            .unwrap();
        tree.layout(Constraints::tight(Size::new(200., 120.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let point = Offset::new(10., 20.);
        assert!(tree.hit_test(point).is_some());
        assert_eq!(tree.pointer_hit_test(point).target(), tree.hit_test(point));
        group.bench_function(format!("overlay_{count}/popups_{portals}"), |b| {
            let mut x = 0;
            b.iter(|| {
                x = (x + 17) % 198;
                std::hint::black_box(tree.pointer_hit_test(Offset::new(x as f32 + 1., 20.)))
            })
        });
        group.bench_function(format!("overlay_target_{count}/popups_{portals}"), |b| {
            b.iter(|| std::hint::black_box(tree.hit_test(std::hint::black_box(point))))
        });
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
