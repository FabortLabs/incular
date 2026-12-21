//! Repaint a laid-out paragraph with a link on each line.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_rendering::PaintCommand;
use incular_text::{TextDecoration, TextSpan, TextStyle};
use incular_widgets::{Text, internal::WidgetTree};
use std::hint::black_box;

fn repaint(c: &mut Criterion) {
    let blue = Color::rgba(0, 0, 255, 255);
    let link = TextStyle::new()
        .decoration(TextDecoration::UNDERLINE)
        .decoration_color(blue);
    for lines in [1, 100, 1000] {
        let span = TextSpan::empty().children((0..lines).flat_map(|_| {
            [
                TextSpan::new("See "),
                TextSpan::new("details").style(link.clone()),
                TextSpan::new(" for this item.\n"),
            ]
        }));
        let mut tree = WidgetTree::new();
        let id = tree
            .mount(Text::rich(span).text_direction(TextDirection::Ltr).into())
            .unwrap();
        tree.layout(Constraints::loose(Size::new(500., 40_000.)))
            .unwrap();
        let display = tree.paint().expanded();
        assert_eq!(
            display
                .commands()
                .iter()
                .filter(|cmd| { matches!(cmd, PaintCommand::Rect { color, .. } if *color == blue) })
                .count(),
            lines
        );
        c.bench_function(&format!("decorated_lines/{lines}"), |b| {
            b.iter(|| {
                tree.mark_paint(id).unwrap();
                black_box(tree.paint())
            });
        });
    }
}

criterion_group!(benches, repaint);
criterion_main!(benches);
