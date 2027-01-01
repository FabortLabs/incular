//! Shared text drawing for custom painters, without a text-engine dependency
//! in the low-level canvas recorder.
use crate::{TextDirection, tree::WidgetTree};
use incular_core::Offset;
use incular_rendering::{Canvas, DisplayList, Paint};
use incular_text::{TextPainter, TextPainterError, TextPainterPaint, TextSpan};

/// Extended canvas operations that shape and paint using the widget text stack.
pub trait CanvasTextExt {
    /// Shapes a span at the supplied width and draws it at the paragraph origin.
    /// Use a retained painter for repeated draws of the same content.
    fn draw_text(
        &mut self,
        span: TextSpan,
        direction: TextDirection,
        max_width: f32,
        origin: Offset,
    ) -> Result<(), TextPainterError>;

    /// Draws a previously laid-out painter. A stale painter fails without
    /// changing the canvas. Inline widget placeholders reserve space only.
    fn draw_text_painter(
        &mut self,
        painter: &TextPainter,
        origin: Offset,
    ) -> Result<(), TextPainterError>;
}

impl CanvasTextExt for Canvas {
    fn draw_text(
        &mut self,
        span: TextSpan,
        direction: TextDirection,
        max_width: f32,
        origin: Offset,
    ) -> Result<(), TextPainterError> {
        let mut painter = TextPainter::with_span(span, direction);
        painter.layout(0., max_width)?;
        self.draw_text_painter(&painter, origin)
    }

    fn draw_text_painter(
        &mut self,
        painter: &TextPainter,
        origin: Offset,
    ) -> Result<(), TextPainterError> {
        painter.paint_styled_operations(origin, |operation, base, runs| match operation {
            TextPainterPaint::DebugBox {
                rect,
                color,
                stroke_width,
            } => {
                self.draw_rect(
                    rect,
                    &Paint::new()
                        .color(color)
                        .stroke()
                        .stroke_width(stroke_width),
                );
            }
            TextPainterPaint::Paragraph { layout, offset } => {
                let mut picture = DisplayList::default();
                WidgetTree::record_paragraph(
                    &mut picture,
                    layout,
                    painter.plain_text(),
                    base,
                    (!runs.is_empty()).then_some(runs),
                    false,
                );
                if offset == Offset::ZERO {
                    self.draw_picture(&picture);
                } else {
                    self.save_transform(incular_core::Transform::translation(offset));
                    self.draw_picture(&picture);
                    self.restore();
                }
            }
        })
    }
}
