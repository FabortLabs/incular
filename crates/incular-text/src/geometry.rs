//! Line geometry shared by whole-text layouts and per-paragraph document
//! layouts, so editing code reads either through one interface.

use crate::engine::ClusterOrder;
use crate::{TextCaretPosition, TextClusterSpan, TextLayout, TextLine, TextMetrics};
use incular_core::Offset;
use incular_rendering::{GlyphPosition, GlyphRun};
use std::sync::Arc;

pub(crate) mod paragraphs;
use paragraphs::{ParagraphIter, Paragraphs};

/// Line geometry of laid-out text: lines in layout coordinates, their caret
/// stops and the overall metrics.
///
/// [`TextLayout`] implements it for one shaped text, and
/// [`TextDocumentLayout`](crate::TextDocumentLayout) for a document laid out
/// paragraph by paragraph.
pub trait TextGeometry {
    fn metrics(&self) -> TextMetrics;

    fn line_count(&self) -> usize;

    fn get_line(&self, index: usize) -> Option<TextLineRef<'_>>;

    fn lines(&self) -> TextLines<'_>;

    /// Lines that may meet the vertical span `top..bottom`, plus one line on
    /// each side; pad the span for glyphs that overhang their line.
    fn lines_between(&self, top: f32, bottom: f32) -> TextLines<'_>;

    /// Index of the line whose `[start, end)` holds `byte`, or the last line
    /// when none does, like Flutter's `Paragraph.getLineBoundary`.
    fn line_for_offset(&self, byte: usize) -> usize;

    /// The visual insertion points of one line in left-to-right screen order.
    fn line_caret_positions(&self, line: usize) -> &[TextCaretPosition];

    /// Finds the nearest stop on a visual line without changing logical
    /// offsets at a bidi join. A pointer on a shared edge belongs to the
    /// glyph on its right, as does a tie at a glyph midpoint.
    fn closest_caret_for_line(&self, line: usize, x: f32) -> Option<TextCaretPosition> {
        let stops = self.line_caret_positions(line);
        // The last of coincident stops on the left belongs to the visual
        // glyph to their right. Conversely the first stop ahead belongs
        // to the glyph immediately to its left.
        let next = stops.partition_point(|stop| stop.x <= x);
        let left = next.checked_sub(1).and_then(|index| stops.get(index));
        let right = stops.get(next);
        match (left, right) {
            (Some(left), Some(right)) if x - left.x < right.x - x => Some(*left),
            (_, Some(right)) => Some(*right),
            (left, None) => left.copied(),
        }
    }

    /// The line at `index`.
    ///
    /// # Panics
    ///
    /// Panics when `index` is not below [`TextGeometry::line_count`].
    fn line(&self, index: usize) -> TextLineRef<'_> {
        self.get_line(index).expect("text line index out of range")
    }
}

/// Layouts are shared as `Arc`s; geometry reads through them unchanged.
impl<T: TextGeometry + ?Sized> TextGeometry for Arc<T> {
    fn metrics(&self) -> TextMetrics {
        (**self).metrics()
    }

    fn line_count(&self) -> usize {
        (**self).line_count()
    }

    fn get_line(&self, index: usize) -> Option<TextLineRef<'_>> {
        (**self).get_line(index)
    }

    fn lines(&self) -> TextLines<'_> {
        (**self).lines()
    }

    fn lines_between(&self, top: f32, bottom: f32) -> TextLines<'_> {
        (**self).lines_between(top, bottom)
    }

    fn line_for_offset(&self, byte: usize) -> usize {
        (**self).line_for_offset(byte)
    }

    fn line_caret_positions(&self, line: usize) -> &[TextCaretPosition] {
        (**self).line_caret_positions(line)
    }
}

impl TextGeometry for TextLayout {
    fn metrics(&self) -> TextMetrics {
        self.metrics
    }

    fn line_count(&self) -> usize {
        self.lines.len()
    }

    fn get_line(&self, index: usize) -> Option<TextLineRef<'_>> {
        let line = self.lines.get(index)?;
        Some(TextLineRef::new(line, index, 0, 0.))
    }

    fn lines(&self) -> TextLines<'_> {
        TextLines::flat(&self.lines, 0, self.lines.len())
    }

    fn lines_between(&self, top: f32, bottom: f32) -> TextLines<'_> {
        let first = self
            .lines
            .partition_point(|line| line.baseline < top)
            .saturating_sub(1);
        let end = (self.lines.partition_point(|line| line.baseline <= bottom) + 1)
            .min(self.lines.len())
            .max(first);
        TextLines::flat(&self.lines, first, end)
    }

    fn line_for_offset(&self, byte: usize) -> usize {
        let last = self.lines.len().saturating_sub(1);
        let line = self.lines.partition_point(|line| line.start <= byte);
        match line.checked_sub(1) {
            Some(line) if byte < self.lines[line].end => line,
            _ => last,
        }
    }

    fn line_caret_positions(&self, line: usize) -> &[TextCaretPosition] {
        TextLayout::line_caret_positions(self, line)
    }
}

/// A line of laid-out text in layout coordinates: byte offsets index the
/// laid-out text and vertical positions are measured from its top.
#[derive(Clone, Copy, Debug)]
pub struct TextLineRef<'a> {
    line: &'a TextLine,
    index: usize,
    byte: usize,
    y: f32,
}

impl<'a> TextLineRef<'a> {
    pub(crate) const fn new(line: &'a TextLine, index: usize, byte: usize, y: f32) -> Self {
        Self {
            line,
            index,
            byte,
            y,
        }
    }

    /// The line's index in its layout.
    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    #[must_use]
    pub const fn start(&self) -> usize {
        self.line.start + self.byte
    }

    /// End of selectable/caret text on this visual line. This excludes a
    /// trailing hard line-break which has no shaped glyph of its own.
    #[must_use]
    pub const fn caret_end(&self) -> usize {
        self.line.caret_end + self.byte
    }

    /// End of decorative ink on this line, excluding breakable whitespace
    /// at the logical end. `text` is the complete laid-out text, not a
    /// slice of this visual line. The caret still reaches the original end.
    #[must_use]
    pub fn decoration_end(&self, text: &str) -> usize {
        let start = self.start();
        let end = self.caret_end();
        text.get(start..end).map_or(end, |line| {
            start
                + line
                    .trim_end_matches(crate::engine::hangs_at_flutter_line_end)
                    .len()
        })
    }

    #[must_use]
    pub const fn end(&self) -> usize {
        self.line.end + self.byte
    }

    #[must_use]
    pub fn top(&self) -> f32 {
        self.line.top + self.y
    }

    /// The measured height of this visual line, including its line spacing.
    #[must_use]
    pub fn height(&self) -> f32 {
        self.line.height
    }

    #[must_use]
    pub fn baseline(&self) -> f32 {
        self.line.baseline + self.y
    }

    /// The unshifted advance; see [`TextLineRef::offset`].
    #[must_use]
    pub const fn width(&self) -> f32 {
        self.line.width
    }

    /// Horizontal alignment offset in text-area coordinates. Glyph and caret
    /// x positions already include it; consumers mapping absolute x
    /// positions add it to `width` instead of re-deriving the alignment.
    #[must_use]
    pub const fn offset(&self) -> f32 {
        self.line.offset
    }

    /// Glyph runs positioned relative to [`TextLineRef::paint_origin`].
    #[must_use]
    pub fn runs(&self) -> &'a [Arc<GlyphRun>] {
        &self.line.runs
    }

    /// Where the line's glyph runs are drawn: the top of its paragraph, or
    /// the layout's origin for a whole-text layout.
    #[must_use]
    pub const fn paint_origin(&self) -> Offset {
        Offset::new(0., self.y)
    }

    /// Positioned glyphs with clusters indexing the laid-out text and y in
    /// the renderer's negative space below the layout's top.
    pub fn glyphs(&self) -> impl ExactSizeIterator<Item = GlyphPosition> + 'a {
        let (byte, y) = (self.byte as u32, self.y);
        self.line.glyphs.iter().map(move |glyph| GlyphPosition {
            offset: Offset::new(glyph.offset.x, glyph.offset.y - y),
            cluster: glyph.cluster + byte,
            ..*glyph
        })
    }

    /// Shaped cluster coverage in visual order; see [`TextClusterSpan`].
    pub fn clusters(
        &self,
    ) -> impl ExactSizeIterator<Item = TextClusterSpan> + DoubleEndedIterator + 'a {
        let byte = self.byte as u32;
        self.line
            .clusters
            .iter()
            .map(move |span| span.shifted(byte))
    }

    /// Visual x-intervals covered by a half-open byte range of the laid-out
    /// text; see [`TextLine::selection_spans`].
    #[must_use]
    pub fn selection_spans(&self, start: usize, end: usize) -> Vec<(f32, f32)> {
        if end < self.byte {
            return Vec::new();
        }
        self.line.selection_spans(
            start.saturating_sub(self.byte),
            end.saturating_sub(self.byte),
        )
    }

    /// Reads the selection spans of many ranges on this line.
    #[doc(hidden)]
    #[must_use]
    pub const fn selection_reader(&self) -> LineSelectionReader<'a> {
        LineSelectionReader {
            line: self.line,
            byte: self.byte,
            read: 0,
            order: ClusterOrder::Unsorted,
            spans: Vec::new(),
        }
    }

    /// The shaped line in the coordinates of the text it was shaped from.
    #[must_use]
    pub const fn shaped(&self) -> &'a TextLine {
        self.line
    }
}

/// [`TextLineRef::selection_spans`] for one range after another, which share
/// a buffer and skip the clusters outside each range where the line's order
/// tells which those are. Finding that order takes a pass over the line, so
/// it waits for a second range.
#[doc(hidden)]
#[derive(Debug)]
pub struct LineSelectionReader<'a> {
    line: &'a TextLine,
    byte: usize,
    read: usize,
    order: ClusterOrder,
    spans: Vec<(f32, f32)>,
}

impl LineSelectionReader<'_> {
    /// The visual intervals from left to right, each clear of the next.
    pub fn spans(&mut self, start: usize, end: usize) -> &[(f32, f32)] {
        self.read += 1;
        if self.read == 2 {
            self.order = ClusterOrder::of(&self.line.clusters);
        }
        if end < self.byte {
            return &[];
        }
        let range = start.saturating_sub(self.byte)..end - self.byte;
        self.line
            .selection_spans_into(self.order, range, &mut self.spans);
        &self.spans
    }
}

/// Iterator over the lines of a [`TextGeometry`].
#[derive(Clone, Debug)]
pub struct TextLines<'a> {
    current: &'a [TextLine],
    byte: usize,
    y: f32,
    index: usize,
    rest: ParagraphIter<'a>,
    remaining: usize,
}

impl<'a> TextLines<'a> {
    /// Lines `first..end` of a whole layout.
    fn flat(lines: &'a [TextLine], first: usize, end: usize) -> Self {
        Self {
            current: &lines[first..],
            byte: 0,
            y: 0.,
            index: first,
            rest: ParagraphIter::default(),
            remaining: end.saturating_sub(first),
        }
    }

    /// Lines `first..end` of a paragraph document.
    #[inline]
    pub(crate) fn paragraph_lines(slots: &'a Paragraphs, first: usize, end: usize) -> Self {
        let mut rest = slots.at_line(first);
        let slot = rest.next().expect("a document has at least one paragraph");
        Self {
            current: &slot.layout.lines[first - slot.first_line..],
            byte: slot.byte,
            y: slot.y,
            index: first,
            rest,
            remaining: end.saturating_sub(first),
        }
    }
}

impl<'a> Iterator for TextLines<'a> {
    type Item = TextLineRef<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        while self.current.is_empty() {
            let slot = self.rest.next()?;
            self.current = &slot.layout.lines;
            self.byte = slot.byte;
            self.y = slot.y;
        }
        let (line, rest) = self.current.split_first()?;
        self.current = rest;
        let line = TextLineRef::new(line, self.index, self.byte, self.y);
        self.index += 1;
        self.remaining -= 1;
        Some(line)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl ExactSizeIterator for TextLines<'_> {}
