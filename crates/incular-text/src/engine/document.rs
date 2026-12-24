//! Documents laid out paragraph by paragraph, for editors of long text.

use super::{LayoutKey, LineCaretStops, TextEngine, TextLayoutOptions};

use crate::geometry::{ParagraphSlot, TextLineRef, TextLines};
use crate::rope::{Rope, Source};
use crate::text_painter::SelectionBoxContext;
use crate::{
    BoxHeightStyle, BoxWidthStyle, TextCaretPosition, TextGeometry, TextMetrics, TextOverflow,
    TextPainterBox, TextRange, TextStyle,
};
use incular_core::Size;
use std::sync::{Arc, OnceLock};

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
    paragraphs: Arc<[ParagraphSlot]>,
    line_count: usize,
    widest_selection_line: OnceLock<f32>,
    pub metrics: TextMetrics,
    /// Caret stops in document coordinates, derived per line on first use.
    line_carets: OnceLock<LineCaretStops>,
}

impl TextDocumentLayout {
    fn new(paragraphs: Arc<[ParagraphSlot]>) -> Self {
        let first = &paragraphs[0];
        let last = &paragraphs[paragraphs.len() - 1];
        let metrics = TextMetrics {
            size: Size::new(
                paragraphs.iter().fold(0f32, |width, slot| {
                    width.max(slot.layout.metrics.size.width)
                }),
                last.y + last.layout.metrics.size.height,
            ),
            baseline: first.y + first.layout.metrics.baseline,
            line_height: last.layout.metrics.line_height,
        };
        let line_count = paragraphs.iter().map(|slot| slot.layout.lines.len()).sum();
        Self {
            paragraphs,
            line_count,
            widest_selection_line: OnceLock::new(),
            metrics,
            line_carets: OnceLock::new(),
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
            .iter()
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
            *self.widest_selection_line.get_or_init(|| {
                self.paragraphs
                    .iter()
                    .map(|slot| slot.layout.longest_selection_line())
                    .fold(0., f32::max)
            })
        });
        let first = self
            .paragraphs
            .partition_point(|slot| slot.byte <= range.start)
            .saturating_sub(1);
        self.paragraphs
            .iter()
            .enumerate()
            .skip(first)
            .take_while(|(_, slot)| slot.byte < range.end)
            .flat_map(|(index, slot)| {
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

    fn slot_for_line(&self, line: usize) -> Option<&ParagraphSlot> {
        let slot = self
            .paragraphs
            .partition_point(|slot| slot.first_line <= line)
            .checked_sub(1)?;
        Some(&self.paragraphs[slot])
    }

    /// Counts the lines at the document's top whose baseline `is_above` a
    /// height.
    fn leading_lines(&self, is_above: impl Fn(f32) -> bool) -> usize {
        let slots = self.paragraphs.partition_point(|slot| {
            let first = slot.layout.lines.first();
            is_above(slot.y + first.map_or(0., |line| line.baseline))
        });
        // The last of those paragraphs may continue below the height.
        slots.checked_sub(1).map_or(0, |slot| {
            let slot = &self.paragraphs[slot];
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

    fn get_line(&self, index: usize) -> Option<TextLineRef<'_>> {
        if index >= self.line_count {
            return None;
        }
        let slot = self.slot_for_line(index)?;
        let line = slot.layout.lines.get(index - slot.first_line)?;
        Some(TextLineRef::new(line, index, slot.byte, slot.y))
    }

    fn lines(&self) -> TextLines<'_> {
        TextLines::paragraphs(&self.paragraphs)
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
        let Some(slot) = self
            .paragraphs
            .partition_point(|slot| slot.byte <= byte)
            .checked_sub(1)
        else {
            return last;
        };
        let slot = &self.paragraphs[slot];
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
        let Some(slot) = self.slot_for_line(line).filter(|_| line < self.line_count) else {
            return &[];
        };
        self.line_carets
            .get_or_init(|| LineCaretStops::new(self.line_count))
            .get_or_init(line, || {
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
        let carried = self
            .retained_documents
            .iter()
            .enumerate()
            .filter(|(_, document)| document.policy == policy)
            .map(|(index, document)| {
                let edges = text.edges(&document.text);
                let (prefix, suffix) = carried_paragraphs(
                    &document.layout.paragraphs,
                    document.text.len(),
                    text,
                    edges,
                );
                let count = document.layout.paragraphs.len();
                (index, prefix, suffix, edges, prefix + count - suffix)
            })
            .max_by_key(|(index, _, _, edges, carried)| {
                // Prefer an exact version and, for equal paragraph reuse,
                // the one with the largest matching byte spans.
                let exact = edges.0 == text.len()
                    && self.retained_documents[*index].text.len() == text.len();
                (
                    exact,
                    *carried,
                    edges.0 + edges.1,
                    std::cmp::Reverse(*index),
                )
            });
        if let Some((index, _, _, edges, _)) = carried
            && edges.0 == text.len()
            && self.retained_documents[index].text.len() == text.len()
        {
            self.diagnostics.cache_hits += 1;
            self.diagnostics.documents_reused += 1;
            let document = self.retained_documents.remove(index);
            let layout = document.layout.clone();
            self.retained_documents.insert(0, document);
            return layout;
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
        let mut slots: Vec<ParagraphSlot> = Vec::with_capacity(paragraph_count);
        let (mut byte_start, mut height, mut line_count) = (0usize, 0f32, 0usize);
        let mut suffix = None;
        if let Some((index, prefix, first_suffix, _, _)) = carried {
            let document = &self.retained_documents[index];
            let previous = document.layout.paragraphs.clone();
            slots.extend_from_slice(&previous[..prefix]);
            let next = &previous[prefix];
            (byte_start, height, line_count) = (next.byte, next.y, next.first_line);
            self.diagnostics.paragraphs_carried += prefix as u64;
            if first_suffix < previous.len() {
                let start = previous[first_suffix].byte + text.len() - document.text.len();
                suffix = Some((previous, first_suffix, start));
            }
        }
        loop {
            if let Some((previous, first, start)) = &suffix
                && *start == byte_start
            {
                let anchor = &previous[*first];
                for slot in &previous[*first..] {
                    slots.push(ParagraphSlot {
                        byte: slot.byte - anchor.byte + byte_start,
                        y: slot.y - anchor.y + height,
                        first_line: slot.first_line - anchor.first_line + line_count,
                        layout: slot.layout.clone(),
                    });
                }
                self.diagnostics.paragraphs_carried += (previous.len() - *first) as u64;
                break;
            }
            let paragraph_end = snapshot.line_end(byte_start);
            let fragment = snapshot.slice(byte_start..paragraph_end);
            let paragraph = fragment.as_ref();
            self.diagnostics.paragraphs_considered += 1;
            let layout = self.document_paragraph(paragraph, style, paragraph_options);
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
        let layout = Arc::new(TextDocumentLayout::new(slots.into()));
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
    paragraphs: &[ParagraphSlot],
    previous_len: usize,
    text: Source<'_>,
    (prefix, shared): (usize, usize),
) -> (usize, usize) {
    let carried = paragraphs
        .partition_point(|slot| slot.byte <= prefix)
        .saturating_sub(1);
    let floor = paragraphs[carried].byte;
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
    let suffix = paragraphs
        .partition_point(|slot| slot.byte < threshold)
        .max(carried);
    (carried, suffix)
}
