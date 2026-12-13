//! `TextStyle::default()` must not allocate: it runs for every `Text::new`.

use incular_tests::alloc::ALLOCATIONS;
use std::cell::Cell;

use incular_text::TextStyle;

#[test]
fn default_text_style_does_not_allocate() {
    // First construction may initialise shared statics.
    drop(TextStyle::default());
    let before = ALLOCATIONS.with(Cell::get);
    for _ in 0..1000 {
        std::hint::black_box(TextStyle::default());
    }
    let allocations = ALLOCATIONS.with(Cell::get) - before;
    assert_eq!(
        allocations, 0,
        "1000 default styles allocated {allocations} times"
    );
}
