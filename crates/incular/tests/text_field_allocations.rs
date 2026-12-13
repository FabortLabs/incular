//! Per-frame allocation budget for a form of many text fields. This binary
//! installs a counting allocator, so it holds only allocation-sensitive tests.

use incular_tests::alloc::ALLOCATIONS;
use std::cell::Cell;
use std::time::{Duration, Instant};

use incular::prelude::*;
use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;

const FIELDS: usize = 50;

#[test]
fn resize_frame_allocations_stay_bounded_for_many_text_fields() {
    let app = Application::new(move |_| {
        let view = SingleChildScrollView::new(Column::new((0..FIELDS).map(|index| {
            Widget::from(incular_controls::TextField::new(
                TextEditingController::with_text(format!("Field value number {index}")),
            ))
        })));
        Directionality::new(TextDirection::Ltr, view).into()
    })
    .expect("application");
    let mut runtime: Runtime = app.into_runtime();
    let mut now = Instant::now();
    let mut width = 800.;
    let mut frame = |runtime: &mut Runtime| {
        now += Duration::from_millis(16);
        width += 1.;
        runtime
            .run_frame_at(Constraints::tight(Size::new(width, 600.)), now)
            .expect("frame");
    };
    for _ in 0..4 {
        frame(&mut runtime);
    }
    let before = ALLOCATIONS.with(Cell::get);
    const FRAMES: usize = 5;
    for _ in 0..FRAMES {
        frame(&mut runtime);
    }
    let per_frame = (ALLOCATIONS.with(Cell::get) - before) / FRAMES;
    eprintln!("allocations per resize frame: {per_frame}");
    assert!(
        per_frame < FIELDS * BUDGET_PER_FIELD,
        "resize frame allocated {per_frame} times for {FIELDS} text fields"
    );
}

const BUDGET_PER_FIELD: usize = 12;
