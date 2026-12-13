//! Logical caret movement and backspace near the end of a text field.
use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use incular_text::TextEditingController;

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("caret_editing");
    for (name, prefix, last) in [
        ("short", "Search ter".to_owned(), "m"),
        ("long_line", "input ".repeat(10_000), "x"),
        ("multiline", "こんにちは世界\r\n".repeat(3_000), "👩🏽‍💻"),
        ("cjk", "日本語".repeat(7_000), "字"),
    ] {
        let controller = TextEditingController::with_text(prefix + last);
        controller.move_end(false);
        group.bench_function(format!("left_right/{name}"), |b| {
            b.iter(|| {
                controller.move_left(false);
                black_box(controller.selection());
                controller.move_right(false);
                black_box(controller.selection())
            })
        });
        group.bench_function(format!("backspace_retype/{name}"), |b| {
            b.iter(|| {
                controller.backspace();
                controller.insert_text(last);
                black_box(controller.selection())
            })
        });
    }
}

criterion_group!(benches, bench);
criterion_main!(benches);
