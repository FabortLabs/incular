//! Record a bilingual label; run with `cargo run -p incular-widgets --example canvas_text`.
use incular_core::{Color, Offset, Size};
use incular_rendering::{Canvas, DisplayList};
use incular_text::{TextDecoration, TextPainterError, TextSpan, TextStyle};
use incular_widgets::{CanvasTextExt, CustomPainter, TextDirection};

struct Label;

impl CustomPainter for Label {
    fn paint(&self, size: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        record_label(&mut canvas, size.width).expect("label width must be nonnegative");
        canvas.finish()
    }
    fn should_repaint(&self, _old: &Self) -> bool {
        false
    }
}

fn record_label(canvas: &mut Canvas, width: f32) -> Result<(), TextPainterError> {
    let emphasis = TextStyle::default()
        .color(Color::rgba(40, 100, 240, 255))
        .decoration(TextDecoration::UNDERLINE);
    let span = TextSpan::new("שלום ").child(TextSpan::new("Incular 🙂").style(emphasis));
    canvas.draw_text(span, TextDirection::Rtl, width, Offset::new(4., 8.))
}

fn main() {
    let picture = Label.paint(Size::new(240., 64.));
    assert!(!picture.commands().is_empty());
}
