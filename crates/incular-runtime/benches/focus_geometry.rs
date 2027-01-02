//! Scrolling a page of focusable controls, whose places on the screen all
//! change with every frame.
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use incular_config::Constraints;
use incular_core::Size;
use incular_gestures::FocusNode;
use incular_runtime::Runtime;
use incular_widgets::{
    Column, Directionality, Focus, Padding, ScrollController, SingleChildScrollView, SizedBox,
    TextDirection, Widget,
};

fn view() -> Constraints {
    Constraints::tight(Size::new(600., 800.))
}

/// `own` paddings around each control, and `shared` ones around them all.
fn page(controls: usize, shared: usize, own: usize, scroll: &ScrollController) -> Runtime {
    let padded =
        |child: Widget, times| (0..times).fold(child, |child, _| Padding::all(0.1, child).into());
    let controls: Vec<Widget> = (0..controls)
        .map(|_| {
            let control = SizedBox::new().width(100.).height(20.);
            padded(Focus::new(control).node(FocusNode::new()).into(), own)
        })
        .collect();
    let page = SingleChildScrollView::new(padded(Column::new(controls).into(), shared))
        .controller(scroll.clone());
    let mut app =
        Runtime::new(Directionality::new(TextDirection::Ltr, page).into()).expect("runtime");
    // As in an app that no screen reader looks at.
    app.set_platform_semantics_enabled(false);
    app.run_frame(view()).expect("first frame");
    app
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("focus_geometry_scroll");
    for (controls, shared, own) in [
        (1, 64, 1),
        (16, 8, 2),
        (1_000, 8, 0),
        (1_000, 8, 3),
        (1_000, 64, 0),
    ] {
        let scroll = ScrollController::new();
        let mut app = page(controls, shared, own, &scroll);
        let mut offset = 0.;
        let name = BenchmarkId::from_parameter(format!("{controls}_shared_{shared}_own_{own}"));
        group.bench_function(name, |b| {
            b.iter(|| {
                offset = (offset + 7.) % 50.;
                scroll.jump_to(offset);
                std::hint::black_box(app.run_frame(view()).expect("frame"))
            })
        });
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
