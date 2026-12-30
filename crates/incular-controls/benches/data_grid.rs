//! `DataGrid`: mounting it over a thousand and a million rows, and one frame
//! of scrolling, moving the selection and resizing a column.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_config::Constraints;
use incular_controls::data_grid::{CellIndex, DataGrid, DataGridController, GridColumn};
use incular_core::Size;
use incular_widgets::{Directionality, TextDirection, Widget, internal::WidgetTree};
use std::time::Instant;

const VIEW: Size = Size {
    width: 1200.0,
    height: 800.0,
};
const COLUMNS: usize = 50;

fn mounted(rows: usize) -> (WidgetTree, DataGridController) {
    let controller = DataGridController::new();
    let columns = (0..COLUMNS).map(|column| {
        GridColumn::new(format!("Column {column}"), move |row: &usize| {
            row * COLUMNS + column
        })
        .width(120.0)
    });
    let grid = DataGrid::from_fn(rows, |row| row, columns)
        .row_height(32.0)
        .frozen_columns(1)
        .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, Widget::from(grid)).into())
        .unwrap();
    frame(&mut tree);
    (tree, controller)
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::tight(VIEW)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    std::hint::black_box(tree.paint());
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("data_grid");
    for rows in [1_000, 1_000_000] {
        group.bench_function(format!("mount_{rows}"), |b| b.iter(|| mounted(rows)));
    }

    // A few pixels move the retained cells, a row height or more also builds
    // new ones, a page replaces every visible cell.
    for (name, step) in [("step_3px", 3.0), ("step_40px", 40.0), ("step_page", 768.0)] {
        let (mut tree, controller) = mounted(1_000_000);
        let vertical = controller.scroll_controllers().1.clone();
        let mut offset = 0.0_f32;
        let mut direction = 1.0_f32;
        group.bench_function(format!("scroll/{name}"), |b| {
            b.iter(|| {
                if !(0.0..=1_000_000.0).contains(&(offset + direction * step)) {
                    direction = -direction;
                }
                offset += direction * step;
                vertical.jump_to(offset);
                frame(&mut tree);
            });
        });
    }

    let (mut tree, controller) = mounted(1_000_000);
    let mut row = 0;
    group.bench_function("move_selection", |b| {
        b.iter(|| {
            row = (row + 1) % 20;
            controller.select(CellIndex::new(row, 1));
            frame(&mut tree);
        });
    });
    let mut wide = false;
    group.bench_function("resize_column", |b| {
        b.iter(|| {
            wide = !wide;
            controller.set_column_width(2, if wide { 130.0 } else { 120.0 });
            frame(&mut tree);
        });
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
