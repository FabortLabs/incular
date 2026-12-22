//! Platform-menu discovery. Desktop hosts ask every active window for its
//! mounted menu bars on each event-loop turn, including pointer-only turns,
//! so this lookup is paid at the input rate rather than the frame rate.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{Column, PlatformMenu, PlatformMenuBar, PlatformMenuItem, Widget};

/// A column of `boxes` leaves under `menus` nested default menu bars.
fn tree(boxes: usize, menus: usize) -> WidgetTree {
    let rows: Vec<Widget> = (0..boxes)
        .map(|_| Widget::box_(Size::new(10., 1.), Color::BLACK))
        .collect();
    let mut root: Widget = Column::new(rows).into();
    for index in 0..menus {
        root = PlatformMenuBar::new(
            [PlatformMenu::with_items(
                format!("Menu {index}"),
                [PlatformMenuItem::new("Open").id("open")],
            )],
            root,
        )
        .into();
    }
    let mut tree = WidgetTree::default();
    tree.mount(root).unwrap();
    tree.layout(Constraints::tight(Size::new(100., boxes as f32 + 1.)))
        .unwrap();
    tree
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("platform_menu_scan");
    for boxes in [100_usize, 10_000, 100_000] {
        for menus in [0_usize, 1, 4] {
            let tree = tree(boxes, menus);
            assert_eq!(tree.platform_menu_bindings().len(), menus);
            group.bench_function(format!("elements_{boxes}/menus_{menus}"), |b| {
                b.iter(|| std::hint::black_box(tree.platform_menu_bindings()))
            });
        }
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
