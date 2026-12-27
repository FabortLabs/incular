//! Tab order of a scope whose controls mix reading directions, as in a
//! right-to-left form with left-to-right codes or numbers. Flutter's
//! reading order picks one control at a time from the topmost band.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_widgets::internal::{ActionId, WidgetTree, action};
use incular_widgets::{Directionality, FocusScope, Positioned, Stack, TextDirection, Widget};

/// Rows of four controls, the left two reading in `leading` direction.
fn form(controls: usize, leading: TextDirection) -> WidgetTree {
    let children: Vec<Widget> = (0..controls)
        .map(|index| {
            let (row, column) = (index / 4, index % 4);
            let direction = if column < 2 {
                leading
            } else {
                TextDirection::Ltr
            };
            Positioned::new(Directionality::new(
                direction,
                action(
                    Size::new(20., 20.),
                    Color::WHITE,
                    ActionId(index as u64 + 1),
                ),
            ))
            .left(column as f32 * 30.)
            .top(row as f32 * 25.)
            .into()
        })
        .collect();
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(TextDirection::Ltr, FocusScope::new(Stack::new(children))).into(),
    )
    .expect("mount form");
    tree.layout(Constraints::tight(Size::new(200., controls as f32 * 7.)))
        .expect("layout form");
    tree
}

// A focusable pane beside a long form, in the same traversal group.
fn side_pane(controls: usize, right: bool) -> WidgetTree {
    let height = (controls.div_ceil(4) * 25 + 4) as f32;
    let children: Vec<Widget> = (0..controls)
        .map(|index| {
            let (x, y, h) = if index == 0 {
                (if right { 150. } else { 0. }, 0., height)
            } else {
                (
                    (index * 3 % 4) as f32 * 30. + 30.,
                    (index / 4) as f32 * 25. + 4.,
                    20.,
                )
            };
            Positioned::new(Directionality::new(
                TextDirection::Ltr,
                action(Size::new(20., h), Color::WHITE, ActionId(index as u64 + 1)),
            ))
            .left(x)
            .top(y)
            .into()
        })
        .collect();
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(TextDirection::Ltr, FocusScope::new(Stack::new(children))).into(),
    )
    .expect("mount panel");
    tree.layout(Constraints::tight(Size::new(200., height)))
        .expect("layout panel");
    tree
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("focus_order");
    group.sample_size(20);
    for controls in [20_usize, 1_000, 10_000] {
        for (name, leading) in [
            ("mixed", TextDirection::Rtl),
            ("uniform", TextDirection::Ltr),
        ] {
            let tree = form(controls, leading);
            assert_eq!(tree.focusable_elements().len(), controls);
            group.bench_function(format!("{name}/{controls}"), |b| {
                b.iter(|| std::hint::black_box(tree.focusable_elements()))
            });
        }
    }
    for controls in [1_024, 10_000] {
        for right in [false, true] {
            let title = if right { "right_pane" } else { "left_pane" };
            let tree = side_pane(controls, right);
            assert_eq!(tree.focusable_elements().len(), controls);
            group.bench_function(format!("{title}/{controls}"), |b| {
                b.iter(|| std::hint::black_box(tree.focusable_elements()))
            });
        }
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
