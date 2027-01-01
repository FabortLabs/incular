//! Frames of pages with many editors or much selectable text, of which
//! nothing but the scroll offset or one composition changes.
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_text::TextEditingController;
use incular_widgets::{
    Column, Directionality, EditableText, ScrollController, SelectionAreaController,
    SingleChildScrollView, SizedBox, Text, TextDirection, Widget,
};
use std::{hint::black_box, time::Duration};

fn mounted(page: Widget) -> Runtime {
    let mut app = Runtime::new(Directionality::new(TextDirection::Ltr, page).into()).unwrap();
    app.set_platform_semantics_enabled(false);
    frame(&mut app);
    app
}

fn frame(app: &mut Runtime) {
    app.run_frame(Constraints::tight(Size::new(600., 800.)))
        .unwrap();
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("text_pages");
    for count in [1, 1_000, 10_000] {
        let rows = (0..count)
            .map(|index| {
                let editor = TextEditingController::with_text(format!("field {index}"));
                let field = EditableText::new(editor);
                SizedBox::from_size(Size::new(200., 20.)).child(field)
            })
            .map(Widget::from)
            .collect::<Vec<_>>();
        let mut app = mounted(SingleChildScrollView::new(Column::new(rows)).into());
        std::thread::sleep(Duration::from_millis(510));
        frame(&mut app);
        group.bench_function(BenchmarkId::new("idle_editors_deadline", count), |b| {
            b.iter(|| black_box(&app).next_frame_deadline())
        });
    }
    for count in [100, 1_000, 5_000] {
        let scroll = ScrollController::new();
        let rows = (0..count)
            .map(|index| Text::new(format!("Paragraph {index} of a page that can be selected")))
            .map(Widget::from)
            .collect::<Vec<_>>();
        let page = SingleChildScrollView::new(Column::new(rows)).controller(scroll.clone());
        let mut app = mounted(Widget::selection_area(
            SelectionAreaController::new(),
            page.into(),
        ));
        let mut offset = 0;
        group.bench_function(BenchmarkId::new("scrolled_selectable_texts", count), |b| {
            b.iter(|| {
                offset = (offset + 1) % 50;
                scroll.jump_to(offset as f32);
                frame(&mut app);
            })
        });
    }
    for len in [8, 4_096] {
        let editor = TextEditingController::with_text("p".repeat(len));
        let field = EditableText::new(editor.clone()).obscure_text(true);
        let mut app = mounted(
            SizedBox::from_size(Size::new(200., 20.))
                .child(field)
                .into(),
        );
        let mut typed = 0;
        group.bench_function(BenchmarkId::new("obscured_composition", len), |b| {
            b.iter(|| {
                typed = typed % 3 + 1;
                editor.set_preedit("a".repeat(typed), None);
                frame(&mut app);
            })
        });
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
