//! Compare the text of persistent snapshots, as undo history does.
//! Keep editing, snapshot creation and string conversion out of the loop.
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use incular_text::{TextEditingController, TextRange};
use std::hint::black_box;

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("editor_snapshots");
    for len in [16, 65_536, 1_048_576] {
        let editor = TextEditingController::with_text("a".repeat(len));
        let original = editor.snapshot();
        editor
            .replace_range_as_user_edit(TextRange::new(len - 1, len), "b")
            .unwrap();
        let edited = editor.snapshot();
        group.bench_function(BenchmarkId::new("last_byte", len), |b| {
            b.iter(|| black_box(&edited).same_text(black_box(&original)))
        });
    }

    let len = 1_048_576;
    let editor = TextEditingController::with_text("a".repeat(len));
    let original = editor.snapshot();
    let independent = TextEditingController::with_text("a".repeat(len)).snapshot();
    editor
        .replace_range_as_user_edit(TextRange::new(0, 1), "b")
        .unwrap();
    let first = editor.snapshot();
    editor
        .replace_range_as_user_edit(TextRange::new(0, 1), "a")
        .unwrap();
    let reverted = editor.snapshot();
    editor
        .replace_range_as_user_edit(TextRange::new(len / 2, len / 2 + 1), "c")
        .unwrap();
    let middle = editor.snapshot();
    for (name, snapshot) in [
        ("same_root", &original),
        ("independent", &independent),
        ("first_byte", &first),
        ("reverted", &reverted),
        ("middle_byte", &middle),
    ] {
        group.bench_function(BenchmarkId::new(name, len), |b| {
            b.iter(|| black_box(snapshot).same_text(black_box(&original)))
        });
    }
    group.finish();
}
criterion_group!(benches, bench);
criterion_main!(benches);
