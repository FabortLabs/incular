//! Documents laid out paragraph by paragraph, for editors of long text.

use super::ahead::Ahead;
use super::{LayoutKey, LineCaretStops, TextEngine, TextLayoutOptions};

use crate::geometry::paragraphs::{ParagraphBuilder, ParagraphRef, ParagraphSlot, Paragraphs};
use crate::geometry::{TextLineRef, TextLines};
use crate::rope::{Lines, Rope, Source};
use crate::text_painter::SelectionBoxContext;
use crate::{
    BoxHeightStyle, BoxWidthStyle, TextCaretPosition, TextGeometry, TextMetrics, TextOverflow,
    TextPainterBox, TextRange, TextStyle,
};
use incular_core::Size;
use std::sync::{Arc, OnceLock, Weak};

/// Text laid out one hard-broken paragraph at a time.
///
/// Each paragraph keeps its own [`TextLayout`](crate::TextLayout), and the document records
/// where each one starts. Laying out an edited version of a document reuses
/// every paragraph before and after the edit: those after it only move, so
/// an edit near the top of a long document costs about as much as one at
/// its end. A [`TextLayout`](crate::TextLayout) of the same text instead stores every line in
/// document coordinates, like Flutter's paragraph, and so rewrites every
/// line after an edit.
///
/// Geometry is read through [`TextGeometry`]; it matches a [`TextLayout`](crate::TextLayout) of
/// the same text laid out with soft wrapping and visible overflow.
#[derive(Debug)]
pub struct TextDocumentLayout {
    paragraphs: Paragraphs,
    line_count: usize,
    widest_selection_line: OnceLock<f32>,
    pub metrics: TextMetrics,
    /// Caret stops in document coordinates, derived per line on first use.
    line_carets: OnceLock<LineCaretStops>,
    // Do not keep any previous version alive for caret reuse.
    previous: Weak<Self>,
}

impl TextDocumentLayout {
    fn new(paragraphs: Paragraphs, previous: Weak<Self>) -> Self {
        let first = paragraphs.at(0);
        let last = paragraphs.at(paragraphs.len() - 1);
        let metrics = TextMetrics {
            size: Size::new(paragraphs.width(), last.y + last.layout.metrics.size.height),
            baseline: first.y + first.layout.metrics.baseline,
            line_height: last.layout.metrics.line_height,
        };
        let line_count = last.first_line + last.layout.lines.len();
        Self {
            paragraphs,
            line_count,
            widest_selection_line: OnceLock::new(),
            metrics,
            line_carets: OnceLock::new(),
            previous,
        }
    }

    /// Number of hard-broken paragraphs; text without a line break has one.
    #[must_use]
    pub fn paragraph_count(&self) -> usize {
        self.paragraphs.len()
    }

    #[must_use]
    pub fn glyph_count(&self) -> usize {
        self.paragraphs
            .iter_from(0)
            .map(|slot| slot.layout.glyph_count())
            .sum()
    }

    /// Styled selection boxes in document coordinates. Only paragraphs
    /// intersecting the selected source range generate boxes. Max width and
    /// spacing use document boundaries, not each paragraph's boundaries.
    #[must_use]
    pub fn boxes_for_selection(
        &self,
        range: TextRange,
        height_style: BoxHeightStyle,
        width_style: BoxWidthStyle,
    ) -> Vec<TextPainterBox> {
        if range.is_empty() {
            return Vec::new();
        }
        let widest = (width_style == BoxWidthStyle::Max).then(|| {
            *self
                .widest_selection_line
                .get_or_init(|| self.paragraphs.longest_selection_line())
        });
        let (first, _) = self.paragraphs.for_byte(range.start);
        self.paragraphs
            .iter_from(first)
            .take_while(|slot| slot.byte < range.end)
            .enumerate()
            .flat_map(|(local_index, slot)| {
                let index = first + local_index;
                let local =
                    TextRange::new(range.start.saturating_sub(slot.byte), range.end - slot.byte);
                slot.layout
                    .boxes_for_selection_in_document(
                        local,
                        height_style,
                        SelectionBoxContext {
                            widest,
                            starts_document: index == 0,
                            ends_document: index + 1 == self.paragraphs.len(),
                        },
                    )
                    .into_iter()
                    .map(move |mut selection| {
                        selection.rect.origin.y += slot.y;
                        selection
                    })
            })
            .collect()
    }

    fn slot_for_line(&self, line: usize) -> Option<ParagraphRef<'_>> {
        self.paragraphs.at_line(line).next()
    }

    /// A carried paragraph has the same document stops if neither its
    /// byte nor its line origin changed. Never populate another cache here.
    fn previous_stops(
        &self,
        line: usize,
        slot: ParagraphRef<'_>,
    ) -> Option<Arc<[TextCaretPosition]>> {
        let previous = self.previous.upgrade()?;
        let stops = previous.line_carets.get()?.cached(line)?;
        let old = previous.slot_for_line(line)?;
        (old.byte == slot.byte
            && old.first_line == slot.first_line
            && Arc::ptr_eq(old.layout, slot.layout))
        .then(|| stops.clone())
    }

    /// Counts the lines at the document's top whose baseline `is_above` a
    /// height.
    fn leading_lines(&self, is_above: impl Fn(f32) -> bool) -> usize {
        let last = self.paragraphs.last_above(&is_above);
        // The last of those paragraphs may continue below the height.
        last.map_or(0, |slot| {
            let lines = &slot.layout.lines;
            slot.first_line + lines.partition_point(|line| is_above(slot.y + line.baseline))
        })
    }
}

impl TextGeometry for TextDocumentLayout {
    fn metrics(&self) -> TextMetrics {
        self.metrics
    }

    fn line_count(&self) -> usize {
        self.line_count
    }

    #[inline]
    fn get_line(&self, index: usize) -> Option<TextLineRef<'_>> {
        if index >= self.line_count {
            return None;
        }
        let slot = self.slot_for_line(index)?;
        let line = slot.layout.lines.get(index - slot.first_line)?;
        Some(TextLineRef::new(line, index, slot.byte, slot.y))
    }

    #[inline]
    fn lines(&self) -> TextLines<'_> {
        TextLines::paragraph_lines(&self.paragraphs, 0, self.line_count)
    }

    fn lines_between(&self, top: f32, bottom: f32) -> TextLines<'_> {
        // The same lines as a whole-text layout: one paragraph can be longer
        // than the viewport, so its lines are cut too.
        let first = self
            .leading_lines(|baseline| baseline < top)
            .saturating_sub(1);
        let end = (self.leading_lines(|baseline| baseline <= bottom) + 1).min(self.line_count);
        TextLines::paragraph_lines(&self.paragraphs, first, end)
    }

    fn line_for_offset(&self, byte: usize) -> usize {
        let last = self.line_count.saturating_sub(1);
        let (_, slot) = self.paragraphs.for_byte(byte);
        let local = byte - slot.byte;
        let lines = &slot.layout.lines;
        match lines
            .partition_point(|line| line.start <= local)
            .checked_sub(1)
        {
            Some(line) if local < lines[line].end => slot.first_line + line,
            _ => last,
        }
    }

    fn line_caret_positions(&self, line: usize) -> &[TextCaretPosition] {
        if line >= self.line_count {
            return &[];
        }
        self.line_carets
            .get_or_init(|| LineCaretStops::new(self.line_count))
            .get_or_init(line, || {
                // Only a miss needs the paragraph's origin.
                let slot = self.slot_for_line(line).expect("a line has a paragraph");
                if let Some(stops) = self.previous_stops(line, slot) {
                    return stops;
                }
                slot.layout
                    .line_caret_positions(line - slot.first_line)
                    .iter()
                    .map(|position| TextCaretPosition {
                        offset: position.offset + slot.byte,
                        line,
                        ..*position
                    })
                    .collect()
            })
    }
}

/// A document layout kept so laying out an edited version can carry over the
/// paragraphs around its change.
pub(super) struct RetainedDocument {
    /// Empty-text key carrying the style, paragraph options and generation.
    policy: LayoutKey<'static>,
    text: Rope,
    layout: Arc<TextDocumentLayout>,
}

/// Document layouts retained for carrying paragraphs into the next edit: a
/// few editors can be edited alternately.
const RETAINED_DOCUMENTS: usize = 4;

impl TextEngine {
    /// Lays out `text` paragraph by paragraph; see [`TextDocumentLayout`].
    ///
    /// Paragraphs are laid out with `options` and visible overflow:
    /// `max_lines` and `overflow` apply to whole-text layouts only.
    pub fn layout_paragraphs(
        &mut self,
        text: &str,
        style: &TextStyle,
        options: TextLayoutOptions,
    ) -> Arc<TextDocumentLayout> {
        self.layout_source(Source::Flat(text), style, options, 0)
    }
    /// Lay out a committed editor without flattening it for shaping.
    #[doc(hidden)]
    pub fn layout_editor(
        &mut self,
        controller: &crate::TextEditingController,
        style: &TextStyle,
        options: TextLayoutOptions,
    ) -> Arc<TextDocumentLayout> {
        let (root, copied) = controller.document_root();
        self.layout_source(Source::Tree(&root), style, options, copied)
    }
    fn layout_source(
        &mut self,
        text: Source<'_>,
        style: &TextStyle,
        options: TextLayoutOptions,
        copied: usize,
    ) -> Arc<TextDocumentLayout> {
        self.diagnostics.layouts_requested += 1;
        self.tick_pools();
        let paragraph_options = TextLayoutOptions {
            max_lines: None,
            overflow: TextOverflow::Visible,
            ..options
        };
        let policy = LayoutKey::new("", style, paragraph_options, self.generation);
        let mut carried = None;
        for (index, document) in self.retained_documents.iter().enumerate() {
            if document.policy != policy {
                continue;
            }
            let edges = text.edges(&document.text);
            if edges.0 == text.len() && document.text.len() == text.len() {
                // The first exact match already wins every tie. Do not walk
                // the older snapshots or search for paragraphs to carry.
                self.diagnostics.cache_hits += 1;
                self.diagnostics.documents_reused += 1;
                self.retained_documents[..=index].rotate_right(1);
                return self.retained_documents[0].layout.clone();
            }
            let (prefix, suffix) = carried_paragraphs(
                &document.layout.paragraphs,
                document.text.len(),
                text,
                edges,
            );
            // Prefer more carried paragraphs, then more matching bytes.
            // In a tie keep the more recently used version.
            let count = document.layout.paragraphs.len();
            let score = (prefix + count - suffix, edges.0 + edges.1);
            if let Some((_, _, _, _, best)) = carried
                && best >= score
            {
                continue;
            }
            carried = Some((index, prefix, suffix, edges, score));
        }
        self.diagnostics.documents_composed += 1;
        let (snapshot, stored) = match text {
            Source::Tree(root) => (root.clone(), copied),
            Source::Flat(s) => match carried {
                Some((index, _, _, edges, _)) => {
                    self.retained_documents[index].text.reconcile(s, edges)
                }
                None => (Rope::new(s), s.len()),
            },
        };
        self.diagnostics.document_snapshot_bytes_copied += stored as u64;
        let paragraph_count = snapshot.breaks() + 1;
        self.reserve_document(paragraph_count);
        let mut slots = ParagraphBuilder::new(paragraph_count);
        let (mut byte_start, mut height, mut line_count) = (0usize, 0f32, 0usize);
        let mut suffix = None;
        let mut caret_source = Weak::new();
        if let Some((index, prefix, first_suffix, _, _)) = carried {
            let document = &self.retained_documents[index];
            let previous = document.layout.clone();
            if previous.line_carets.get().is_some() {
                caret_source = Arc::downgrade(&previous);
            }
            slots.prefix(&previous.paragraphs, prefix);
            let next = previous.paragraphs.at(prefix);
            (byte_start, height, line_count) = (next.byte, next.y, next.first_line);
            self.diagnostics.paragraphs_carried += prefix as u64;
            if first_suffix < previous.paragraphs.len() {
                let start =
                    previous.paragraphs.at(first_suffix).byte + text.len() - document.text.len();
                suffix = Some((previous, first_suffix, start));
            }
        }
        let mut lines = Lines::new(&snapshot);
        let mut ahead = Ahead::new(self);
        // The paragraphs from here on are carried.
        let end = suffix
            .as_ref()
            .map_or(text.len() + 1, |(_, _, start)| *start);
        loop {
            if let Some((previous, first, start)) = &suffix
                && *start == byte_start
            {
                slots.suffix(&previous.paragraphs, *first, byte_start, height, line_count);
                self.diagnostics.paragraphs_carried += (previous.paragraphs.len() - *first) as u64;
                break;
            }
            let fragment = lines.from(byte_start);
            let paragraph = fragment.as_ref();
            let paragraph_end = byte_start + paragraph.len();
            self.diagnostics.paragraphs_considered += 1;
            let layout = self.next_paragraph(
                &mut ahead,
                (byte_start, paragraph),
                style,
                paragraph_options,
                || {
                    let (mut lines, mut next) = (Lines::new(&snapshot), paragraph_end + 1);
                    std::iter::from_fn(move || {
                        let start = next;
                        let paragraph = (start < end).then(|| lines.from(start))?;
                        next += paragraph.len() + 1;
                        Some((start, paragraph))
                    })
                },
            );
            let (y, first_line) = (height, line_count);
            height += layout.metrics.size.height;
            line_count += layout.lines.len();
            slots.push(ParagraphSlot {
                byte: byte_start,
                y,
                first_line,
                layout,
            });
            if paragraph_end == text.len() {
                break;
            }
            byte_start = paragraph_end + 1; // include the hard break
        }
        let layout = Arc::new(TextDocumentLayout::new(slots.finish(), caret_source));
        self.retained_documents.truncate(RETAINED_DOCUMENTS - 1);
        self.retained_documents.insert(
            0,
            RetainedDocument {
                policy: policy.into_owned(),
                text: snapshot,
                layout: layout.clone(),
            },
        );
        layout
    }
}

/// Paragraphs of `previous` that `text` shares, as the number carried
/// unchanged from the start and the index of the first one carried from the
/// end (the paragraph count when none is).
///
/// Paragraph `k` and everything before it are unchanged when the common
/// byte prefix reaches the start of paragraph `k`, so paragraphs before the
/// one holding the first change are carried. Paragraph `j` and everything
/// after it are unchanged when the common byte suffix covers the hard break
/// before it, or when the whole previous text follows a new hard break. The
/// suffix starts at or after the first recomposed paragraph in both texts,
/// so no paragraph is carried twice.
fn carried_paragraphs(
    paragraphs: &Paragraphs,
    previous_len: usize,
    text: Source<'_>,
    (prefix, shared): (usize, usize),
) -> (usize, usize) {
    let (carried, slot) = paragraphs.for_byte(prefix);
    let floor = slot.byte;
    if carried == 0
        && shared == previous_len
        && text.len() > previous_len
        && text.byte(text.len() - previous_len - 1) == b'\n'
    {
        return (0, 0);
    }
    // Lowest start whose preceding hard break is shared and which lands at
    // or after `floor` in the new text.
    let threshold = floor
        .max((floor + previous_len).saturating_sub(text.len()))
        .max(previous_len - shared + 1);
    let suffix = (paragraphs.for_byte(threshold - 1).0 + 1).max(carried);
    (carried, suffix)
}
