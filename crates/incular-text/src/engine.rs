//! Parley-backed text shaping, fallback, bidi ordering, and line breaking.
//!
//! Incular deliberately keeps its renderer-facing glyph protocol small. Parley
//! owns all font discovery, fallback selection and shaping; this module only
//! translates its positioned glyph runs into `incular-rendering` commands.

use super::{
    FontFamily, FontStyle, LineHeight, TextAffinity, TextAlign, TextHeightBehavior,
    TextLeadingDistribution, TextOverflow, TextStyle,
};
use crate::spans::{StyledTextRun, WidgetSpanAlignment};
use icu_segmenter::GraphemeClusterSegmenter;
pub use incular_assets::FontId;
use incular_assets::{FontBytes, FontHandle};
use incular_config::TextDirection;
use incular_core::compact_sort::CompactSort as _;
use incular_core::fast_hash::{FastHashMap, FastHasher};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{GlyphPosition, GlyphRun};
use parley::{
    Alignment, AlignmentOptions, BaseDirection, FontContext, FontWeight as ParleyFontWeight,
    InlineBox, Layout, LayoutContext, PositionedLayoutItem, StyleProperty,
};
use std::ops::Range;
mod ahead;
mod document;
mod inline;
mod pool;
pub use document::TextDocumentLayout;
use inline::{
    PLACEHOLDER_CHAR, apply_strut, center_middle_boxes, inline_box, placeholders_in,
    shaped_placeholder_text,
};
pub use inline::{TextPlaceholder, TextPlaceholderBox, TextStrut};
use pool::{
    DEFAULT_CACHE_BYTE_BUDGET, LAYOUT_CACHE_CAPACITY, LayoutPool, RetainedBytes, ShapedParagraph,
    WidthFreeLayout, WidthLayouts,
};

use std::{
    borrow::Cow,
    collections::HashSet,
    hash::{Hash, Hasher},
    sync::{Arc, OnceLock},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextMetrics {
    pub size: Size,
    pub baseline: f32,
    pub line_height: f32,
}

/// The two natural widths of a shaped paragraph, before any viewport
/// padding or decorations are applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextIntrinsicWidths {
    /// Width with every ordinary soft line break taken.
    pub min: f32,
    /// Width with no soft line breaks taken.
    pub max: f32,
}

/// A shaped cluster's selectable source coverage, in text-area coordinates
/// with `left <= right`. Spans follow visual order, so a logical byte
/// range can cover several disjoint spans in mixed-direction text.
/// Consumers merge spans intersecting a selection instead of assuming
/// the range maps to one rectangle. Zero-advance clusters are kept because
/// they still own caret stops; selection ignores them.
///
/// Byte offsets are `u32`, like [`GlyphPosition::cluster`]: a line keeps
/// one span per cluster, a document one per character.
#[derive(Clone, Copy, Debug)]
pub struct TextClusterSpan {
    pub start: u32,
    /// The end offset, with [`Self::RTL`] set in a right-to-left run: a
    /// separate flag would take four bytes of every span.
    end_and_direction: u32,
    pub left: f32,
    pub right: f32,
}

impl TextClusterSpan {
    const RTL: u32 = 1 << 31;

    /// A cluster covering `source` between `left` and `right`.
    ///
    /// # Panics
    ///
    /// Panics if `source` ends at 2 GiB or beyond.
    #[must_use]
    pub const fn new(source: std::ops::Range<u32>, left: f32, right: f32, rtl: bool) -> Self {
        assert!(source.end < Self::RTL, "text beyond 2 GiB");
        Self {
            start: source.start,
            end_and_direction: if rtl {
                source.end | Self::RTL
            } else {
                source.end
            },
            left,
            right,
        }
    }

    /// The end of the covered source bytes.
    #[must_use]
    pub const fn end(&self) -> u32 {
        self.end_and_direction & !Self::RTL
    }

    /// Whether the cluster belongs to a right-to-left run.
    #[must_use]
    pub const fn is_rtl(&self) -> bool {
        self.end_and_direction & Self::RTL != 0
    }

    /// The same cluster covering other source bytes.
    #[must_use]
    pub const fn with_source(&self, source: std::ops::Range<u32>) -> Self {
        Self::new(source, self.left, self.right, self.is_rtl())
    }

    /// The same cluster in a text its own starts `bytes` into.
    pub(crate) const fn shifted(&self, bytes: u32) -> Self {
        self.with_source(self.start + bytes..self.end() + bytes)
    }

    /// The covered source bytes.
    #[must_use]
    pub const fn range(&self) -> std::ops::Range<usize> {
        self.start as usize..self.end() as usize
    }
}

impl TextLine {
    /// Visual x-intervals covered by a half-open logical byte range on
    /// this line. Collapsed and reversed ranges yield nothing by
    /// policy; callers pass normalized ranges and never rely on
    /// rejection. Caret rendering stays separate: collapsed positions
    /// highlight nothing here and resolve through caret stops instead.
    ///
    /// Four granularities meet here and are not interchangeable: the
    /// range arrives in UTF-8 bytes (clamped to char boundaries
    /// upstream, so mid-char bytes never arrive); shaping clusters are
    /// the coverage granularity (a range splitting a cluster expands
    /// to the whole shaped cluster, since no visual edge exists
    /// inside it); visual order comes from the stored spans, never
    /// from re-sorting bytes or glyphs downstream. Touching spans
    /// merge; genuinely disjoint spans stay separate. An empty line
    /// covered by a nonempty range yields its caret point. Join controls
    /// are excluded from source coverage without adding caret stops inside
    /// the complete shaping cluster.
    #[must_use]
    pub fn selection_spans(&self, start: usize, end: usize) -> Vec<(f32, f32)> {
        let mut spans = Vec::new();
        self.collect_selection_spans(&self.clusters, start..end, &mut spans);
        spans
    }

    /// [`Self::selection_spans`] into a buffer, visiting only the clusters
    /// that `order`, the one this line's clusters are in, leaves in question.
    pub(crate) fn selection_spans_into(
        &self,
        order: ClusterOrder,
        range: Range<usize>,
        spans: &mut Vec<(f32, f32)>,
    ) {
        let clusters = order.overlapping(&self.clusters, range.start, range.end);
        self.collect_selection_spans(clusters, range, spans);
    }

    fn collect_selection_spans(
        &self,
        clusters: &[TextClusterSpan],
        Range { start, end }: Range<usize>,
        spans: &mut Vec<(f32, f32)>,
    ) {
        spans.clear();
        if start >= end {
            return;
        }
        // Most lines tile in visual order. Extend the current interval as
        // we go so a long selection never buffers every individual cluster.
        let mut ordered = true;
        for span in clusters {
            let range = span.range();
            if !(span.left < span.right && range.start < end && start < range.end) {
                continue;
            }
            if let Some(last) = spans.last_mut() {
                if span.left.total_cmp(&last.0).is_lt() {
                    ordered = false;
                } else if span.left <= last.1 {
                    last.1 = last.1.max(span.right);
                    continue;
                }
            }
            spans.push((span.left, span.right));
        }
        if spans.is_empty() && self.start == self.end && start <= self.start && self.end <= end {
            spans.push((self.offset, self.offset));
        }
        if !ordered {
            // Out-of-order clusters can bridge gaps between earlier intervals.
            spans.compact_sort_by(|left, right| left.0.total_cmp(&right.0));
            spans.dedup_by(|next, last| {
                if next.0 > last.1 {
                    return false;
                }
                last.1 = last.1.max(next.1);
                true
            });
        }
    }
}

fn is_breakable_unicode_separator(c: char) -> bool {
    matches!(c, '\u{1680}' | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200a}' | '\u{205f}' | '\u{3000}')
}

pub(crate) fn hangs_at_flutter_line_end(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{2028}' | '\u{2029}')
        || is_breakable_unicode_separator(c)
}

#[derive(Clone, Debug)]
pub struct TextLine {
    pub runs: Arc<[Arc<GlyphRun>]>,
    pub glyphs: Arc<[GlyphPosition]>,
    pub clusters: Arc<[TextClusterSpan]>,
    pub width: f32,
    /// Unshifted visible advance, excluding the logically trailing whitespace.
    pub visible_advance: f32,
    /// Logically trailing whitespace that remains available to the caret.
    pub hanging_advance: f32,
    /// Horizontal alignment offset in text-area coordinates. Glyph and
    /// caret x positions already include it; `width` stays the unshifted
    /// advance so extent checks keep working. Consumers mapping absolute
    /// x positions must add this to `width` instead of re-deriving the
    /// alignment.
    pub offset: f32,
    /// Snapped top of the line box, in layout coordinates.
    pub top: f32,
    pub baseline: f32,
    /// Post-leading ascent and descent, before line-box rounding.
    pub ascent: f32,
    pub descent: f32,
    /// Natural content ascent before height behavior and strut.
    pub unscaled_ascent: f32,
    /// Rounded height used to stack the next visual line.
    pub height: f32,
    pub start: usize,
    /// End of selectable/caret text on this visual line. This excludes a
    /// trailing hard line-break which has no shaped glyph of its own.
    pub caret_end: usize,
    pub end: usize,
}

#[derive(Clone, Debug)]
pub struct FontRunDebug {
    pub range: std::ops::Range<usize>,
    pub font: FontId,
    pub direction: &'static str,
    /// Tight font height in logical pixels, before strut or paragraph leading.
    pub caret_height: f32,
    /// Baseline-to-top distance for the natural font box.
    pub caret_ascent: f32,
}

/// A visual insertion point emitted by the shaping engine.
///
/// A logical byte offset can have two distinct visual positions at a bidi run
/// boundary. `affinity` keeps those positions separate, matching the concept
/// used by Parley's cursor implementation and preventing an arrow key from
/// jumping through a right-to-left run in logical UTF-8 order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextCaretPosition {
    pub offset: usize,
    pub affinity: TextAffinity,
    pub x: f32,
    pub line: usize,
}

#[derive(Clone, Debug)]
struct ClusterPosition {
    range: std::ops::Range<usize>,
    left: f32,
    right: f32,
    rtl: bool,
    ligature_start: bool,
    ligature_continuation: bool,
}

// Most labels fit inline. Avoid allocating a separate range index until
// a line is long enough to benefit from hashed lookup.
#[derive(Default)]
struct LineClusters {
    positions: smallvec::SmallVec<[ClusterPosition; 16]>,
    by_range: FastHashMap<(usize, usize), usize>,
    /// Set once a second run starts. Clusters of one run cover disjoint byte
    /// ranges, so only a cluster split across runs needs merging, and the
    /// common one-run line skips the range lookup.
    merge: bool,
}

impl LineClusters {
    fn clear(&mut self) {
        self.positions.clear();
        self.by_range.clear();
        self.merge = false;
    }

    /// Compact adjacent ligature components in visual order, reusing the
    /// cluster buffer. Only the last component determines whether the next
    /// one can join. In RTL the start closes the group instead of opening it.
    fn merge_ligature_components(&mut self) {
        self.positions.dedup_by(|next, group| {
            if !group.can_join(next) {
                return false;
            }
            group.include_bounds(next);
            group.ligature_start = next.ligature_start;
            group.ligature_continuation = next.ligature_continuation;
            true
        });
    }

    fn start_run(&mut self) {
        self.merge |= !self.positions.is_empty();
    }

    fn insert(&mut self, position: ClusterPosition) {
        let len = self.positions.len();
        if !self.merge {
            self.positions.push(position);
            return;
        }
        let key = (position.range.start, position.range.end);
        let index = if len < self.positions.inline_size() {
            self.positions
                .iter()
                .position(|p| p.range == position.range)
                .unwrap_or(len)
        } else {
            if self.by_range.is_empty() {
                self.by_range.extend(
                    self.positions
                        .iter()
                        .enumerate()
                        .map(|(i, p)| ((p.range.start, p.range.end), i)),
                );
            }
            *self.by_range.entry(key).or_insert(len)
        };
        if index == len {
            self.positions.push(position);
        } else {
            let existing = &mut self.positions[index];
            existing.include_bounds(&position);
            existing.ligature_start |= position.ligature_start;
            existing.ligature_continuation |= position.ligature_continuation;
        }
    }
}

impl ClusterPosition {
    fn include_bounds(&mut self, other: &Self) {
        self.range.start = self.range.start.min(other.range.start);
        self.range.end = self.range.end.max(other.range.end);
        self.left = self.left.min(other.left);
        self.right = self.right.max(other.right);
    }

    fn can_join(&self, other: &Self) -> bool {
        // Neither flag means an ordinary cluster. Both mean a complete
        // ligature. Neither can absorb a neighbour or cross a join control.
        self.ligature_start != self.ligature_continuation
            && other.ligature_start != other.ligature_continuation
            && self.rtl == other.rtl
            && if self.rtl {
                self.ligature_continuation && other.range.end == self.range.start
            } else {
                other.ligature_continuation && self.range.end == other.range.start
            }
    }
}

/// A short layout keeps a slot per line. A long layout allocates pages
/// on demand, grouped so that a caret in a large document needs just
/// one directory entry per 2048 lines, one group and one page.
#[derive(Clone, Debug)]
pub(crate) enum LineCaretStops {
    Flat(Arc<[CaretStopSlot]>),
    Paged(Arc<CaretStopPages>),
}

// Keep the paged variant a thin pointer. A second slice pointer in
// LineCaretStops would add a word to every TextLayout.
#[derive(Debug)]
pub(crate) struct CaretStopPages {
    groups: Box<[OnceLock<Box<PageGroup>>]>,
}

type CaretStopSlot = OnceLock<Arc<[TextCaretPosition]>>;
// Each level of a sparse lookup allocates a small table. A 32-line
// page holds 768 bytes of slots on 64-bit platforms.
const PAGE_SIZE: usize = 32;
const PAGES_PER_GROUP: usize = 64;
type CaretPage = [CaretStopSlot; PAGE_SIZE];
type PageGroup = [OnceLock<Box<CaretPage>>; PAGES_PER_GROUP];

impl LineCaretStops {
    // Even one page, its group and the directory take about as much
    // space as 80 slots. Prefer a single allocation on short layouts.
    const FLAT_LINES: usize = 128;

    pub(crate) fn new(lines: usize) -> Self {
        if lines <= Self::FLAT_LINES {
            Self::Flat((0..lines).map(|_| OnceLock::new()).collect())
        } else {
            let groups = lines.div_ceil(PAGE_SIZE * PAGES_PER_GROUP);
            Self::Paged(Arc::new(CaretStopPages {
                groups: (0..groups).map(|_| OnceLock::new()).collect(),
            }))
        }
    }

    /// Look up a line in a previous layout without populating its cache.
    fn cached(&self, line: usize) -> Option<&Arc<[TextCaretPosition]>> {
        let slot = match self {
            Self::Flat(slots) => slots.get(line)?,
            Self::Paged(pages) => {
                let page = line / PAGE_SIZE;
                let group = pages.groups.get(page / PAGES_PER_GROUP)?.get()?;
                &group[page % PAGES_PER_GROUP].get()?[line % PAGE_SIZE]
            }
        };
        slot.get()
    }

    /// The stops of `line`, derived by `derive` on first use. `line` must
    /// be below the line count given to [`Self::new`].
    pub(crate) fn get_or_init(
        &self,
        line: usize,
        derive: impl FnOnce() -> Arc<[TextCaretPosition]>,
    ) -> &[TextCaretPosition] {
        let slot = match self {
            Self::Flat(slots) => &slots[line],
            Self::Paged(pages) => {
                let page = line / PAGE_SIZE;
                let group = pages.groups[page / PAGES_PER_GROUP]
                    .get_or_init(|| Box::new(std::array::from_fn(|_| OnceLock::new())));
                let slots = group[page % PAGES_PER_GROUP]
                    .get_or_init(|| Box::new(std::array::from_fn(|_| OnceLock::new())));
                &slots[line % PAGE_SIZE]
            }
        };
        slot.get_or_init(derive)
    }
}

#[derive(Clone, Debug)]
pub struct TextLayout {
    pub lines: Arc<[TextLine]>,
    pub metrics: TextMetrics,
    pub font_runs: Arc<[FontRunDebug]>,
    /// Only a layout of several runs asks for one.
    font_run_index: OnceLock<Box<FontRunIndex>>,
    retained_source_end: usize,
    natural_width: f32,
    /// Caret stops of every line, usually derived on first use. Layouts
    /// containing join controls retain the complete shaping boundaries
    /// before selection coverage excludes those controls.
    caret_positions: OnceLock<Arc<[TextCaretPosition]>>,
    /// Per-line caret stops derived on demand when `caret_positions` was not
    /// retained, so locating the caret in a long document derives one line
    /// instead of every stop of every line.
    line_carets: OnceLock<LineCaretStops>,
    /// Whether the source had content outside the retained layout's visible
    /// bounds. `Visible` layouts deliberately leave this false.
    pub overflowed: bool,
    /// Per-range colors of a rich paragraph whose styled runs differ in color.
    /// Empty for plain text, where the paint color applies to every glyph.
    pub color_runs: Arc<[TextColorRun]>,
    /// Background coverage is retained only for text that requests a background.
    pub backgrounds: Option<Arc<[TextBackgroundRect]>>,
    /// Where each inline placeholder box was placed (Flutter
    /// `getBoxesForPlaceholders`), in paragraph coordinates. Empty without
    /// placeholders.
    pub placeholders: Arc<[TextPlaceholderBox]>,
    /// Signed paint-only advances by visual line. A negative advance
    /// denotes a marker on the left of an RTL source edge.
    pub(crate) discretionary_advances: Option<Arc<Vec<(usize, f32)>>>,
    /// Boxed, because few layouts have a strut.
    pub(crate) strut: Option<Box<StrutLines>>,
    pub(crate) selection_run_heights: SelectionRunHeights,
}

/// What a layout with a strut keeps about its lines.
#[derive(Clone, Debug)]
pub(crate) struct StrutLines {
    pub(crate) strut: TextStrut,
    /// Each line's ascent and descent before the strut expanded or replaced
    /// its box. Empty for text with inline boxes.
    pub(crate) content: Box<[(f32, f32)]>,
}

/// The explicit line heights of a text's runs. Plain text has at most one.
type SelectionRunHeights = smallvec::SmallVec<[SelectionRunHeight; 1]>;

#[derive(Clone, Debug)]
pub(crate) struct SelectionRunHeight {
    pub(crate) range: Range<usize>,
    pub(crate) height: f32,
    pub(crate) leading: TextLeadingDistribution,
}

fn selection_run_heights(
    text: &str,
    style: &TextStyle,
    runs: &[StyledTextRun],
    behavior: TextHeightBehavior,
) -> SelectionRunHeights {
    let run_height = |range, style: &TextStyle| {
        let height = match style.line_height? {
            LineHeight::Normal => return None,
            LineHeight::Multiplier(value) => style.size * value,
            LineHeight::Absolute(value) => value,
        };
        Some(SelectionRunHeight {
            range,
            height,
            leading: style
                .leading_distribution
                .unwrap_or(behavior.leading_distribution),
        })
    };
    if runs.is_empty() {
        run_height(0..text.len(), style).into_iter().collect()
    } else {
        runs.iter()
            .filter_map(|run| run_height(run.range.clone(), &run.style))
            .collect()
    }
}

#[derive(Clone, Debug)]
struct FontRunIndex {
    source: Arc<[FontRunDebug]>,
    indexes: Arc<[usize]>,
}

/// The background of a shaped run. Plain backgrounds take their color from
/// the live style; rich spans can supply their own color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextBackgroundRect {
    pub line: usize,
    pub rect: Rect,
    pub color_override: Option<Color>,
}

/// A byte range of a rich paragraph painted in one color.
#[derive(Clone, Debug, PartialEq)]
pub struct TextColorRun {
    pub range: Range<usize>,
    pub color: Color,
    pub blend: crate::TextForegroundBlend,
}

/// Paragraph-level layout controls. They deliberately describe behavior in
/// Incular terms and do not expose Parley builder types.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLayoutOptions {
    pub max_width: Option<f32>,
    pub align: TextAlign,
    /// Explicit paragraph base direction; `None` retains automatic detection.
    pub text_direction: Option<TextDirection>,
    pub soft_wrap: bool,
    pub max_lines: Option<usize>,
    pub overflow: TextOverflow,
    /// Flutter's `TextHeightBehavior`: where an explicit line height's
    /// leading goes. It has no effect without one.
    pub height_behavior: TextHeightBehavior,
    /// Flutter's `StrutStyle`, resolved by [`TextEngine::resolve_strut`]: the
    /// minimum (or, when forced, exact) ascent and descent of every line.
    pub strut: Option<TextStrut>,
}

impl TextLayoutOptions {
    #[must_use]
    pub const fn new(max_width: Option<f32>, align: TextAlign) -> Self {
        Self {
            max_width,
            align,
            text_direction: None,
            soft_wrap: true,
            max_lines: None,
            overflow: TextOverflow::Clip,
            height_behavior: TextHeightBehavior {
                apply_height_to_first_ascent: true,
                apply_height_to_last_descent: true,
                leading_distribution: TextLeadingDistribution::Proportional,
            },
            strut: None,
        }
    }

    #[must_use]
    pub const fn height_behavior(mut self, behavior: TextHeightBehavior) -> Self {
        self.height_behavior = behavior;
        self
    }

    /// Applies a resolved strut to every line (Flutter `strutStyle`).
    #[must_use]
    pub const fn strut(mut self, strut: Option<TextStrut>) -> Self {
        self.strut = strut;
        self
    }

    #[must_use]
    pub const fn soft_wrap(mut self, soft_wrap: bool) -> Self {
        self.soft_wrap = soft_wrap;
        self
    }

    #[must_use]
    pub const fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = Some(direction);
        self
    }

    /// The width soft breaks keep lines within, if they are taken.
    fn wrap_width(&self) -> Option<f32> {
        self.max_width.filter(|_| self.soft_wrap)
    }

    /// The line count beyond which lines are measured but never shown. The
    /// first line always counts as shown: it gives the layout its metrics.
    /// So does every line when the last one alone drops its leading.
    fn hidden_beyond(&self) -> Option<usize> {
        self.max_lines
            .filter(|_| {
                self.overflow != TextOverflow::Visible
                    && self.height_behavior.apply_height_to_last_descent
            })
            .map(|limit| limit.max(1))
    }

    #[must_use]
    pub const fn max_lines(mut self, max_lines: Option<usize>) -> Self {
        self.max_lines = max_lines;
        self
    }

    #[must_use]
    pub const fn overflow(mut self, overflow: TextOverflow) -> Self {
        self.overflow = overflow;
        self
    }
}

impl Default for TextLayoutOptions {
    fn default() -> Self {
        Self::new(None, TextAlign::Start)
    }
}

impl TextLayout {
    /// Rebuilds only the foreground map of a retained styled paragraph.
    /// The new runs must keep the original geometry, text and source ranges.
    /// The cached layout and glyphs stay shared when the map is unchanged.
    #[doc(hidden)]
    pub fn refresh_span_foregrounds(layout: &mut Arc<Self>, runs: &[StyledTextRun]) {
        let colors = color_runs(runs);
        if layout.color_runs != colors {
            Arc::make_mut(layout).color_runs = colors;
        }
    }

    /// Repositions a paragraph whose width and line breaks stay fixed.
    /// Justification changes spacing within lines and must be shaped again.
    #[doc(hidden)]
    pub fn realign_fixed_width(
        layout: &mut Arc<Self>,
        width: f32,
        align: TextAlign,
        direction: TextDirection,
    ) {
        debug_assert_ne!(align, TextAlign::Justify);
        let factor = match (align, direction) {
            (TextAlign::Left, _)
            | (TextAlign::Start, TextDirection::Ltr)
            | (TextAlign::End, TextDirection::Rtl) => 0.,
            (TextAlign::Center, _) => 0.5,
            _ => 1.,
        };
        let rtl = direction == TextDirection::Rtl;
        let no_source = layout.retained_source_end == 0;
        let marks = layout.discretionary_advances.clone();
        let offset = |index, line: &TextLine| {
            // An empty paragraph can have a phantom space from shaping its
            // font sample, but the sample has no effect on visible alignment.
            if no_source && line.glyphs.is_empty() && line.clusters.is_empty() {
                return width * factor;
            }
            let advance = marks
                .as_ref()
                .and_then(|marks| {
                    marks
                        .binary_search_by_key(&index, |&(line, _)| line)
                        .ok()
                        .map(|i| marks[i].1)
                })
                .unwrap_or(0.);
            // Shaping includes hanging whitespace in the advance. It lies
            // outside the line's aligned body, on the left for RTL.
            let free = width - line.width + line.hanging_advance - advance.abs();
            let left_marker = (-advance).max(0.);
            if rtl {
                free.max(0.) * factor + free.min(0.) - line.hanging_advance + left_marker
            } else {
                free.max(0.) * factor + left_marker
            }
        };
        if layout
            .lines
            .iter()
            .enumerate()
            .all(|(index, line)| line.offset == offset(index, line))
        {
            return;
        }
        let layout = Arc::make_mut(layout);
        let lines = Arc::make_mut(&mut layout.lines);
        let deltas: Vec<_> = lines
            .iter()
            .enumerate()
            .map(|(index, line)| offset(index, line) - line.offset)
            .collect();
        for (index, (line, &dx)) in lines.iter_mut().zip(&deltas).enumerate() {
            if dx == 0. {
                continue;
            }
            line.offset = offset(index, line);
            for cluster in Arc::make_mut(&mut line.clusters) {
                cluster.left += dx;
                cluster.right += dx;
            }
            let move_glyphs = |glyphs: &mut Arc<[GlyphPosition]>| {
                for glyph in Arc::make_mut(glyphs) {
                    glyph.offset.x += dx;
                }
            };
            let shared = line.runs.len() == 1 && Arc::ptr_eq(&line.glyphs, &line.runs[0].glyphs);
            for run in Arc::make_mut(&mut line.runs) {
                move_glyphs(&mut Arc::make_mut(run).glyphs);
            }
            if shared {
                line.glyphs = line.runs[0].glyphs.clone();
            } else {
                move_glyphs(&mut line.glyphs);
            }
        }
        if let Some(backgrounds) = &mut layout.backgrounds {
            for background in Arc::make_mut(backgrounds) {
                background.rect.origin.x += deltas[background.line];
            }
        }
        if !layout.placeholders.is_empty() {
            for placed in Arc::make_mut(&mut layout.placeholders) {
                placed.rect.origin.x += deltas[placed.line];
            }
        }
        if let Some(carets) = layout.caret_positions.get_mut() {
            // Join controls need the original full caret map, before their
            // invisible clusters were excluded from selection coverage.
            for caret in Arc::make_mut(carets) {
                caret.x += deltas[caret.line];
            }
        }
        layout.line_carets.take();
    }

    /// Finds the shaped font covering this UTF-8 byte. Its natural
    /// dimensions do not include extra line spacing or a strut.
    #[must_use]
    pub fn font_run_at(&self, byte: usize) -> Option<&FontRunDebug> {
        if self.font_runs.len() <= 1 {
            return self
                .font_runs
                .first()
                .filter(|run| run.range.contains(&byte));
        }
        let indexed = self.font_run_index.get_or_init(|| {
            let mut indexes: Vec<_> = (0..self.font_runs.len()).collect();
            indexes.compact_sort_by_key(|&index| self.font_runs[index].range.start);
            Box::new(FontRunIndex {
                source: self.font_runs.clone(),
                indexes: indexes.into(),
            })
        });
        // Public debug records may be replaced by consumers. Stay correct
        // even if they substitute a different array after the first lookup.
        if !Arc::ptr_eq(&indexed.source, &self.font_runs) {
            return self.font_runs.iter().find(|run| run.range.contains(&byte));
        }
        let runs = &indexed.indexes;
        let index = runs.partition_point(|&index| self.font_runs[index].range.start <= byte);
        let run = &self.font_runs[*runs.get(index.checked_sub(1)?)?];
        run.range.contains(&byte).then_some(run)
    }

    /// Last retained source byte, exclusive. A synthesized ellipsis does
    /// not occupy any byte of the original text.
    #[must_use]
    pub const fn retained_source_end(&self) -> usize {
        self.retained_source_end
    }

    /// The width of the widest line when only hard breaks end a line and no
    /// line limit hides any of them, trailing whitespace included. A
    /// shrink-wrapping paragraph box takes this width however its own lines
    /// wrapped.
    #[must_use]
    pub const fn natural_width(&self) -> f32 {
        self.natural_width
    }

    #[must_use]
    pub fn glyph_count(&self) -> usize {
        self.lines.iter().map(|line| line.glyphs.len()).sum()
    }

    /// Returns the visual insertion points for one laid-out line in
    /// left-to-right screen order.
    #[must_use]
    pub fn line_caret_positions(&self, line: usize) -> &[TextCaretPosition] {
        // A document can carry many one-line paragraphs across edits.
        // Their line cache would hold exactly the same stops as their
        // full cache, with an extra allocation and indirection.
        if line == 0 && self.lines.len() == 1 {
            return self
                .caret_positions
                .get_or_init(|| self.derive_caret_positions());
        }
        if let Some(caret_positions) = self.caret_positions.get() {
            // Retained stops are grouped by ascending line.
            let start = caret_positions.partition_point(|position| position.line < line);
            let end = caret_positions.partition_point(|position| position.line <= line);
            return &caret_positions[start..end];
        }
        if line >= self.lines.len() {
            return &[];
        }
        self.line_carets
            .get_or_init(|| LineCaretStops::new(self.lines.len()))
            .get_or_init(line, || {
                let mut positions = Vec::new();
                self.push_line_caret_positions(line, &mut positions);
                positions.into()
            })
    }

    fn derive_caret_positions(&self) -> Arc<[TextCaretPosition]> {
        let mut positions = Vec::with_capacity(
            self.lines
                .iter()
                .map(|line| line.clusters.len() * 2 + 2)
                .sum(),
        );
        for index in 0..self.lines.len() {
            self.push_line_caret_positions(index, &mut positions);
        }
        positions.into()
    }

    /// Two stops per cluster (logical start and end, placed by direction),
    /// plus the line's start and caret end when no cluster supplies them,
    /// sorted into screen order.
    fn push_line_caret_positions(&self, index: usize, positions: &mut Vec<TextCaretPosition>) {
        let line = &self.lines[index];
        let stop = |offset, affinity, x| TextCaretPosition {
            offset,
            affinity,
            x,
            line: index,
        };
        let first = positions.len();
        for cluster in line.clusters.iter() {
            let range = cluster.range();
            let (left, right) = if cluster.is_rtl() {
                (range.end, range.start)
            } else {
                (range.start, range.end)
            };
            let (left_affinity, right_affinity) = if cluster.is_rtl() {
                (TextAffinity::Upstream, TextAffinity::Downstream)
            } else {
                (TextAffinity::Downstream, TextAffinity::Upstream)
            };
            positions.push(stop(left, left_affinity, cluster.left));
            positions.push(stop(right, right_affinity, cluster.right));
        }
        let line_stops = &positions[first..];
        if !line_stops.iter().any(|stop| stop.offset == line.start) {
            positions.push(stop(line.start, TextAffinity::Downstream, line.offset));
        }
        if line.caret_end > line.start
            && !positions[first..]
                .iter()
                .any(|stop| stop.offset == line.caret_end)
        {
            positions.push(stop(
                line.caret_end,
                TextAffinity::Upstream,
                line.offset + line.width,
            ));
        }
        // Keep coincident stops in visual cluster order: the left glyph's
        // trailing stop precedes the right glyph's leading stop, regardless
        // of which has the smaller logical byte offset.
        positions[first..].compact_sort_by(|left, right| left.x.total_cmp(&right.x));
    }
}

/// Layout/cache counters. Legacy field names are retained for source
/// compatibility; Parley performs fallback and coverage resolution internally.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextDiagnostics {
    pub layouts_requested: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub font_resolution_requests: u64,
    pub font_resolution_cache_hits: u64,
    pub font_resolution_cache_misses: u64,
    pub coverage_queries: u64,
    pub fallback_runs: u64,
    pub fallback_fonts_used: u64,
    pub missing_clusters: u64,
    pub shaping_runs: u64,
    /// Fresh shapes of the template glyph used for strut font metrics.
    pub strut_font_shapes: u64,
    /// Resolutions reusing previously shaped strut font metrics.
    pub strut_font_hits: u64,
    // Task 15 document-granularity instrumentation.
    /// Paragraphs examined by the document path.
    pub paragraphs_considered: u64,
    /// Paragraphs that required fresh shaping (cache misses at paragraph
    /// granularity).
    pub paragraphs_reshaped: u64,
    /// Parley layouts satisfied entirely from cache.
    pub parley_layouts_reused: u64,
    /// Multi-paragraph documents assembled from retained paragraphs.
    pub documents_composed: u64,
    /// New UTF-8 leaf payload in composed paragraph-editor snapshots.
    /// Includes controller splice leaves shared with layout. Excludes transient staging, legacy strings and shaping data.
    pub document_snapshot_bytes_copied: u64,
    /// Multi-paragraph documents returned whole from the cache.
    pub documents_reused: u64,
    /// Layouts served from one laid out at another width: a single line that
    /// fits both, or a paragraph that breaks at the same places at both.
    pub width_reuses: u64,
    /// Times a layout pool doubled because its working set did not fit.
    pub cache_growths: u64,
    /// Times a grown layout pool shrank back because its working set had
    /// become far smaller than its capacity.
    pub cache_shrinks: u64,
    /// Leading paragraphs carried unchanged from an earlier composition.
    pub paragraphs_carried: u64,
    /// Wrapping paragraphs re-broken at a new width without reshaping.
    pub shapes_reused: u64,
    /// Candidate prefixes shaped to place an overflow ellipsis.
    pub ellipsis_candidates_shaped: u64,
}

/// Identity of a retained layout. Lookups borrow the text and font names, so
/// a hit copies nothing; only a pool insert takes an owned copy
/// (`into_owned`).
#[derive(Clone, PartialEq, Eq)]
struct LayoutKey<'a> {
    text: Cow<'a, str>,
    family: Cow<'a, FontFamily>,
    fallbacks: Cow<'a, Arc<[FontFamily]>>,
    size: u32,
    weight: u16,
    style: FontStyle,
    language: Option<parley::style::Language>,
    line_height: Option<(u8, u32)>,
    letter_spacing: u32,
    word_spacing: u32,
    font_variations: Option<Arc<str>>,
    font_features: Option<Arc<str>>,
    has_background: bool,
    width: Option<u32>,
    align: TextAlign,
    text_direction: Option<TextDirection>,
    soft_wrap: bool,
    max_lines: Option<usize>,
    overflow: TextOverflow,
    height_behavior: TextHeightBehavior,
    leading_distribution: Option<TextLeadingDistribution>,
    strut: Option<([u32; 5], bool)>,
    generation: u64,
}

/// Hashes everything but the width, which the pools mix in: a request looks
/// in one pool without its width and in another with it, and reads its text
/// once for both.
impl Hash for LayoutKey<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self {
            text,
            family,
            fallbacks,
            size,
            weight,
            style,
            language,
            line_height,
            letter_spacing,
            word_spacing,
            font_variations,
            font_features,
            has_background,
            width: _,
            align,
            text_direction,
            soft_wrap,
            max_lines,
            overflow,
            height_behavior,
            leading_distribution,
            strut,
            generation,
        } = self;
        (text, family, fallbacks, size, weight, style, language).hash(state);
        (line_height, letter_spacing, word_spacing).hash(state);
        (font_variations, font_features, has_background, align).hash(state);
        (text_direction, soft_wrap, max_lines, overflow).hash(state);
        (height_behavior, leading_distribution, strut, generation).hash(state);
    }
}

impl<'a> LayoutKey<'a> {
    fn new(
        text: &'a str,
        style: &'a TextStyle,
        options: TextLayoutOptions,
        generation: u64,
    ) -> Self {
        Self {
            text: Cow::Borrowed(text),
            family: Cow::Borrowed(&style.family),
            fallbacks: Cow::Borrowed(&style.fallback_families),
            size: style.size.to_bits(),
            weight: style.weight.0,
            style: style.style,
            language: shaping_language(style),
            line_height: style.line_height.map(|lh| match lh {
                crate::LineHeight::Normal => (0, 0),
                crate::LineHeight::Multiplier(m) => (1, m.to_bits()),
                crate::LineHeight::Absolute(a) => (2, a.to_bits()),
            }),
            letter_spacing: style.letter_spacing.to_bits(),
            word_spacing: effective_word_spacing(style).to_bits(),
            font_variations: style.font_variations.clone(),
            font_features: style.font_features.clone(),
            has_background: style.effective_background_color().is_some(),
            width: options.max_width.map(f32::to_bits),
            align: options.align,
            text_direction: options.text_direction,
            soft_wrap: options.soft_wrap,
            max_lines: options.max_lines,
            overflow: options.overflow,
            height_behavior: options.height_behavior,
            leading_distribution: style.leading_distribution,
            strut: options.strut.map(TextStrut::key),
            generation,
        }
    }

    fn into_owned(self) -> LayoutKey<'static> {
        LayoutKey {
            text: Cow::Owned(self.text.into_owned()),
            family: Cow::Owned(self.family.into_owned()),
            fallbacks: Cow::Owned(self.fallbacks.into_owned()),
            size: self.size,
            weight: self.weight,
            style: self.style,
            language: self.language,
            line_height: self.line_height,
            letter_spacing: self.letter_spacing,
            word_spacing: self.word_spacing,
            font_variations: self.font_variations,
            font_features: self.font_features,
            has_background: self.has_background,
            width: self.width,
            align: self.align,
            text_direction: self.text_direction,
            soft_wrap: self.soft_wrap,
            max_lines: self.max_lines,
            overflow: self.overflow,
            height_behavior: self.height_behavior,
            leading_distribution: self.leading_distribution,
            strut: self.strut,
            generation: self.generation,
        }
    }
}

#[derive(Clone)]
struct ApplicationFont {
    blob: parley::fontique::Blob<u8>,
    alias: Option<Arc<str>>,
    /// Goes when another font of its family comes.
    gives_way: bool,
}

// Fonts every engine on this thread registers, in registration order.
thread_local! {
    static APPLICATION_FONTS: std::cell::RefCell<Vec<ApplicationFont>> =
        std::cell::RefCell::new(fonts_of_the_app());
    static SYSTEM_FONT_REVISION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static USES_SYSTEM_FONTS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    // The platform fonts of the revision kept beside them.
    static SYSTEM_FONTS: std::cell::RefCell<Option<(u64, SystemFonts)>> =
        const { std::cell::RefCell::new(None) };
    // The files of the same revision's fonts that something still uses.
    static SYSTEM_FONT_FILES: std::cell::RefCell<Option<(u64, parley::fontique::SourceCache)>> =
        const { std::cell::RefCell::new(None) };
}

/// Whether engines that [`TextEngine::new`] makes on the calling (UI) thread
/// find the platform's fonts, which they do by default. Returns the earlier
/// answer.
///
/// Without them, text uses only the fonts [`register_application_font`] adds,
/// so it measures and looks the same on every machine. Engines made earlier
/// keep their fonts.
pub fn set_system_fonts_enabled(enabled: bool) -> bool {
    USES_SYSTEM_FONTS.replace(enabled)
}

/// The fonts in the app's `Incular.toml`, which every thread's engines start
/// with. A page loads them after this list may have been used, so its host
/// calls [`register_app_font`] instead.
fn fonts_of_the_app() -> Vec<ApplicationFont> {
    if cfg!(target_arch = "wasm32") {
        Vec::new()
    } else {
        let fonts = incular_assets::app_fonts().iter().cloned();
        fonts.map(ApplicationFont::from).collect()
    }
}

impl From<incular_assets::AppFont> for ApplicationFont {
    /// Shares the bytes, which may be a file mapping.
    fn from(font: incular_assets::AppFont) -> Self {
        Self {
            blob: parley::fontique::Blob::new(Arc::new(font.bytes)),
            alias: Some(font.family),
            gives_way: false,
        }
    }
}

/// Registers a font of the app's `Incular.toml` on the current UI thread.
/// Only a browser host calls this, once it has loaded the font: elsewhere
/// engines have them from the start.
pub fn register_app_font(font: incular_assets::AppFont) {
    APPLICATION_FONTS.with(|fonts| fonts.borrow_mut().push(font.into()));
}

/// The platform's fonts, or the thread that is looking for them.
enum SystemFonts {
    #[cfg(not(target_arch = "wasm32"))]
    Loading(std::thread::JoinHandle<parley::fontique::Collection>),
    Loaded(Box<parley::fontique::Collection>),
}

/// Starts looking for the platform's fonts on a thread of its own, unless
/// this thread already has or awaits those of its current revision.
///
/// Fontconfig parses its configuration and sorts every installed font once
/// for each generic family. An application creates its engine before it opens
/// a window and a GPU device, and lays out its first text after that.
fn request_system_fonts() {
    // A page has no system fonts to look for, and no threads.
    #[cfg(not(target_arch = "wasm32"))]
    {
        let revision = SYSTEM_FONT_REVISION.get();
        SYSTEM_FONTS.with_borrow_mut(|fonts| {
            if fonts
                .as_ref()
                .is_none_or(|(found_at, _)| *found_at != revision)
            {
                // Without a thread, the first text looks for them itself.
                *fonts = std::thread::Builder::new()
                    .name("incular-fonts".into())
                    .spawn(load_system_fonts)
                    .ok()
                    .map(|loading| (revision, SystemFonts::Loading(loading)));
            }
        });
    }
}

fn load_system_fonts() -> parley::fontique::Collection {
    use parley::fontique::{Collection, CollectionOptions};

    #[cfg_attr(
        not(target_os = "windows"),
        expect(unused_mut, reason = "only Windows adds fallbacks")
    )]
    let mut collection = Collection::new(CollectionOptions {
        system_fonts: true,
        ..Default::default()
    });
    #[cfg(target_os = "windows")]
    add_symbol_fallback(&mut collection);
    collection
}

/// A font collection of the platform's fonts as of this thread's current
/// discovery revision.
///
/// Engines clone one shared collection instead of each loading the
/// platform's font configuration and scanning its fonts again. Clones share
/// the scanned font list and the fallback families looked up so far, and
/// keep the fonts each engine registers to themselves.
fn system_font_collection() -> parley::fontique::Collection {
    let revision = SYSTEM_FONT_REVISION.get();
    SYSTEM_FONTS.with_borrow_mut(|fonts| {
        let current = fonts.take().filter(|(found_at, _)| *found_at == revision);
        let collection = match current.map(|(_, fonts)| fonts) {
            Some(SystemFonts::Loaded(collection)) => *collection,
            // A panic there has been reported; it repeats here, in the
            // application's own thread.
            #[cfg(not(target_arch = "wasm32"))]
            Some(SystemFonts::Loading(loading)) => {
                loading.join().unwrap_or_else(|_| load_system_fonts())
            }
            None => load_system_fonts(),
        };
        *fonts = Some((revision, SystemFonts::Loaded(Box::new(collection.clone()))));
        collection
    })
}

/// The platform's font files that this thread's engines have open, as of its
/// current discovery revision.
///
/// It only knows the files that an engine, a layout or a renderer still
/// holds, so it keeps none open. With a list of its own, each engine mapped
/// the same files again. So did one engine: Fontique lets go of a font that
/// the last 128 paragraphs did not use, while the engine's font handle held
/// on to the file, and the next paragraph in that font opened it once more.
///
/// A font notice starts another list, because a file may have changed.
fn system_font_files() -> parley::fontique::SourceCache {
    let revision = SYSTEM_FONT_REVISION.get();
    SYSTEM_FONT_FILES.with_borrow_mut(|files| {
        let current = files.take().filter(|(opened_at, _)| *opened_at == revision);
        let (_, files) = files.insert(
            current.unwrap_or_else(|| (revision, parley::fontique::SourceCache::new_shared())),
        );
        files.clone()
    })
}

/// The fonts of an engine, which wait for the platform's until one is needed.
fn font_context(context: &mut Option<FontContext>, system_fonts: bool) -> &mut FontContext {
    use parley::fontique::{Collection, CollectionOptions};

    context.get_or_insert_with(|| FontContext {
        collection: if system_fonts {
            system_font_collection()
        } else {
            Collection::new(CollectionOptions {
                system_fonts: false,
                ..Default::default()
            })
        },
        source_cache: if system_fonts {
            system_font_files()
        } else {
            Default::default()
        },
    })
}

/// Lets text in the scripts Segoe UI covers fall back to Segoe UI Symbol.
///
/// Symbols such as `⚙` and `✎` belong to no script. Fontique asks
/// DirectWrite for one fallback family per script, from a sample of its
/// letters, which never names the font with the symbols; DirectWrite's own
/// fallback, by character, does.
#[cfg(target_os = "windows")]
fn add_symbol_fallback(collection: &mut parley::fontique::Collection) {
    use parley::fontique::Script;

    let Some(symbols) = collection.family_id("Segoe UI Symbol") else {
        return;
    };
    for script in [*b"Zyyy", *b"Latn", *b"Grek", *b"Cyrl"] {
        let script = Script::from_bytes(script);
        // Looking the system's family up first keeps it ahead of the symbols.
        let mut families: Vec<_> = collection.fallback_families(script).collect();
        families.push(symbols);
        collection.set_fallbacks(script, families.into_iter());
    }
}

/// Registers a TrueType/OpenType font with every [`TextEngine`] on the
/// calling (UI) thread, including engines created earlier.
///
/// Families from these fonts also fill any generic family (`sans-serif`,
/// `serif`, `monospace`, ...) the platform leaves empty. Browser targets have
/// no system fonts, so a web application must register at least one font
/// before text can render; there every later font joins the generic families
/// too, as the fallback for characters the earlier ones lack. Native
/// platforms keep their system generics and fallback.
pub fn register_application_font(bytes: impl Into<Vec<u8>>) {
    enqueue_application_font(bytes.into(), None);
}

/// Registers the font with a family alias on the current UI thread.
/// Existing engines apply it on their next layout, invalidating stale
/// fallback results. Use the full package-qualified key for a package font.
pub fn register_application_font_as(family: impl Into<Arc<str>>, bytes: impl Into<Vec<u8>>) {
    enqueue_application_font(bytes.into(), Some(family.into()));
}

/// Registers the font that a host without system fonts brings, on the current
/// UI thread. A font of the same family that is registered later takes its
/// place instead of joining the family, where the two would mix.
pub fn register_default_font(family: impl Into<Arc<str>>, bytes: &'static [u8]) {
    let font = ApplicationFont {
        blob: parley::fontique::Blob::new(Arc::new(bytes)),
        alias: Some(family.into()),
        gives_way: true,
    };
    APPLICATION_FONTS.with(|fonts| fonts.borrow_mut().push(font));
}

fn enqueue_application_font(bytes: Vec<u8>, alias: Option<Arc<str>>) {
    let font = ApplicationFont {
        blob: parley::fontique::Blob::from(bytes),
        alias,
        gives_way: false,
    };
    APPLICATION_FONTS.with(|fonts| fonts.borrow_mut().push(font));
}

#[derive(Default)]
struct MissingCharacters {
    /// Every character reported so far; each is reported once.
    reported: HashSet<char>,
    pending: Vec<char>,
    listener: Option<std::rc::Rc<dyn Fn()>>,
}

thread_local! {
    static MISSING_CHARACTERS: std::cell::RefCell<MissingCharacters> =
        std::cell::RefCell::new(MissingCharacters::default());
}

/// Calls `listener` on the calling (UI) thread after a layout finds
/// characters no font could draw. The listener runs during layout: it should
/// only schedule work, then collect the characters with
/// [`take_missing_characters`]. Hosts without system fonts use this to load
/// a font that covers them and [`register_application_font`] it.
pub fn set_missing_characters_listener(listener: impl Fn() + 'static) {
    MISSING_CHARACTERS.with_borrow_mut(|missing| {
        missing.listener = Some(std::rc::Rc::new(listener));
    });
}

/// Returns the characters this thread's layouts drew with a missing glyph
/// since the last call. Each character is reported once per thread, even if
/// no font ever covers it.
#[must_use]
pub fn take_missing_characters() -> Vec<char> {
    MISSING_CHARACTERS.with_borrow_mut(|missing| std::mem::take(&mut missing.pending))
}

/// Lets this thread's layouts report every missing character anew, for a test
/// that runs several applications after each other.
pub fn forget_missing_characters() {
    MISSING_CHARACTERS.with_borrow_mut(|missing| {
        missing.reported.clear();
        missing.pending.clear();
    });
}

fn note_missing_characters(text: &str) {
    let listener = MISSING_CHARACTERS.with_borrow_mut(|missing| {
        let before = missing.pending.len();
        for character in text.chars() {
            // Layout controls and spaces have no glyph to load.
            if character.is_whitespace() || character.is_control() {
                continue;
            }
            if missing.reported.insert(character) {
                missing.pending.push(character);
            }
        }
        (missing.pending.len() > before)
            .then(|| missing.listener.clone())
            .flatten()
    });
    if let Some(listener) = listener {
        listener();
    }
}

/// The sole owner of font discovery and app-registered fonts. Parley owns the
/// actual font collection and resolves scripts, bidi direction and fallback.
pub struct TextEngine {
    instance_id: u64,
    /// One `FontHandle` per distinct font blob. Handles share the font bytes
    /// through a single `Arc`, so every cached text layout references the
    /// same allocation instead of holding a private copy of the whole font
    /// file (the Task 15 root cause of ~500 KB retained per shaped string
    /// and a full-file memcpy plus full-file hash per glyph run).
    font_handles: FastHashMap<(usize, usize, u32), FontHandle>,
    /// Handles of the variable font instances shaped last, most recent
    /// first; see [`Self::font_instance`].
    font_instances: Vec<FontHandle>,
    /// Set by the first text or font, see [`font_context`].
    font_context: Option<FontContext>,
    system_fonts: bool,
    system_font_revision: u64,
    /// Successful local and application registrations in discovery order.
    /// Their blobs share storage with the font collection.
    registered_fonts: Vec<ApplicationFont>,
    layout_context: LayoutContext<()>,
    /// The buffers of the last shaped paragraph; see `recycle_shape`.
    shape_buffers: Layout<()>,
    generation: u64,
    /// Count of thread application fonts already registered here.
    application_fonts: usize,
    /// Layouts that hold for the width they were laid out at, keyed with it,
    /// and wrapped ones that hold for a range of widths, keyed without; see
    /// `retained_layout`.
    cache: LayoutPool<WidthLayouts>,
    /// Width-independent single-line layouts keyed without their width; see
    /// `retained_layout`.
    unwrapped: LayoutPool<WidthFreeLayout>,
    /// Shaped Parley layouts of paragraphs that wrapped or whose intrinsic
    /// widths were measured, keyed without their width; see `shape_raw`.
    shaped: LayoutPool<ShapedParagraph>,
    /// Small MRU of font-only strut metrics. Repeated edits use the same
    /// template glyph metrics rather than reshaping it on each layout.
    strut_font_metrics: Vec<(LayoutKey<'static>, (f32, f32, f32))>,
    /// Approximate bytes the three pools may retain together; see
    /// `set_cache_byte_budget`.
    cache_byte_budget: usize,
    /// Recent compositions, most recent first; see `carried_paragraphs`.
    documents: Vec<ComposedDocument>,
    /// Recent document layouts, most recent first; see `layout_paragraphs`.
    retained_documents: Vec<document::RetainedDocument>,
    diagnostics: TextDiagnostics,
    /// Text handed to Parley so far; see [`ahead`].
    shaped_bytes: u64,
    /// The widths at which the paragraph `shape_raw` broke last breaks the
    /// same way, if they are known.
    same_breaks: Option<Range<f32>>,
    /// Inline boxes of the rich paragraph being laid out by
    /// `layout_rich_with_options`; empty otherwise.
    placeholders: Vec<TextPlaceholder>,
}

/// The longest text shaped into the engine's own buffers. Growing them costs
/// a label more than copying a shape that is retained; for longer text it is
/// the other way round, and it moves its own buffers into the pool.
const RECYCLED_SHAPE_BYTES: usize = 256;

/// Variable font instances whose handles are shared: the weights and optical
/// sizes on a screen.
const FONT_INSTANCES: usize = 16;

/// Compositions retained for carrying paragraphs into the next edit: a few
/// fields or editor groups can be edited alternately.
const COMPOSED_DOCUMENTS: usize = 4;

/// The share of the engine's byte budget for each of the two finished-layout
/// pools: width-independent lines, and layouts tied to one width.
const fn finished_share(budget: usize) -> usize {
    budget / 8 * 3
}

/// The shaped pool's quarter of the budget.
const fn shaped_share(budget: usize) -> usize {
    budget / 4
}

/// Composition state at the start of one paragraph.
#[derive(Clone, Copy)]
struct ParagraphStart {
    byte: usize,
    line: usize,
    font_run: usize,
    width: f32,
    natural_width: f32,
    height: f32,
    line_height: f32,
    overflowed: bool,
}

/// A composed document, kept so composing an edited version can carry over
/// the paragraphs before its first change instead of rebasing every line,
/// and so an unchanged document is returned whole.
struct ComposedDocument {
    /// Empty-text key carrying the style, paragraph options and generation.
    policy: LayoutKey<'static>,
    /// Requested overflow, which can clip `layout`.
    overflow: TextOverflow,
    text: String,
    /// Every composed line, before any clipping.
    lines: Arc<[TextLine]>,
    font_runs: Arc<[FontRunDebug]>,
    starts: Arc<[ParagraphStart]>,
    layout: Arc<TextLayout>,
}

/// Lines of a previous composition that an edit left in place after the
/// edited paragraphs: [`TextEngine::layout_document`] shares their glyph
/// runs, which carry no byte offsets, while their vertical position holds.
struct CarriedSuffix {
    lines: Arc<[TextLine]>,
    starts: Arc<[ParagraphStart]>,
    /// The first byte of the new text whose paragraph may be carried: its
    /// paragraph and the hard break before it are unchanged.
    from: usize,
    /// Bytes the suffix moved by: its new offset less its old one.
    moved: isize,
}

impl CarriedSuffix {
    /// The previous composition's runs for line `line` of the paragraph that
    /// now starts at `byte` and `height`, when that paragraph is carried and
    /// started at the same height before.
    fn runs(&self, byte: usize, height: f32, line: usize) -> Option<Arc<[Arc<GlyphRun>]>> {
        if byte < self.from {
            return None;
        }
        let old = byte.checked_add_signed(-self.moved)?;
        let index = self
            .starts
            .binary_search_by_key(&old, |start| start.byte)
            .ok()?;
        let start = self.starts[index];
        if start.height.to_bits() != height.to_bits() {
            return None;
        }
        let end = self
            .starts
            .get(index + 1)
            .map_or(self.lines.len(), |next| next.line);
        let line = start.line + line;
        (line < end).then(|| self.lines[line].runs.clone())
    }
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    #[must_use]
    pub fn new() -> Self {
        Self::with_system_fonts(USES_SYSTEM_FONTS.get())
    }

    /// Creates an engine whose fallback may be limited to registered fonts.
    /// Headless tests and embedded hosts can opt out of platform discovery
    /// without changing the application's default font policy.
    #[must_use]
    pub fn with_system_fonts(system_fonts: bool) -> Self {
        static IDS: incular_core::IdGenerator = incular_core::IdGenerator::new();
        if system_fonts {
            request_system_fonts();
        }
        Self {
            instance_id: IDS.next(),
            font_handles: FastHashMap::default(),
            font_instances: Vec::new(),
            font_context: None,
            system_fonts,
            system_font_revision: SYSTEM_FONT_REVISION.get(),
            registered_fonts: Vec::new(),
            layout_context: LayoutContext::new(),
            shape_buffers: Layout::new(),
            generation: 1,
            application_fonts: 0,
            cache: LayoutPool::new(finished_share(DEFAULT_CACHE_BYTE_BUDGET)),
            unwrapped: LayoutPool::new(finished_share(DEFAULT_CACHE_BYTE_BUDGET)),
            shaped: LayoutPool::new(shaped_share(DEFAULT_CACHE_BYTE_BUDGET)),
            strut_font_metrics: Vec::new(),
            cache_byte_budget: DEFAULT_CACHE_BYTE_BUDGET,
            documents: Vec::new(),
            retained_documents: Vec::new(),
            diagnostics: TextDiagnostics::default(),
            shaped_bytes: 0,
            same_breaks: None,
            placeholders: Vec::new(),
        }
    }

    /// Runs `f` with this thread's shared measuring engine.
    ///
    /// Application code that measures text while building or inside a
    /// `LayoutBuilder` should use this instead of `TextEngine::new()`: a new
    /// engine starts with an empty cache and reshapes every string on every
    /// rebuild, while the shared engine keeps layouts across frames. A nested
    /// call from inside `f` gets a temporary engine rather than panicking.
    pub fn with_shared<R>(f: impl FnOnce(&mut Self) -> R) -> R {
        thread_local! {
            static SHARED: std::cell::RefCell<TextEngine> =
                std::cell::RefCell::new(TextEngine::new());
        }
        SHARED.with(|shared| match shared.try_borrow_mut() {
            Ok(mut engine) => {
                if engine.system_fonts != USES_SYSTEM_FONTS.get() {
                    *engine = Self::new();
                }
                engine.sync_system_fonts();
                f(&mut engine)
            }
            Err(_) => f(&mut Self::new()),
        })
    }

    #[must_use]
    pub const fn diagnostics(&self) -> TextDiagnostics {
        let mut diagnostics = self.diagnostics;
        diagnostics.cache_growths =
            self.cache.growths + self.unwrapped.growths + self.shaped.growths;
        diagnostics.cache_shrinks =
            self.cache.shrinks + self.unwrapped.shrinks + self.shaped.shrinks;
        diagnostics
    }

    /// Approximate bytes the layout pools may retain together. Defaults to
    /// 32 MiB.
    #[must_use]
    pub const fn cache_byte_budget(&self) -> usize {
        self.cache_byte_budget
    }

    /// Bounds the approximate bytes retained by the layout pools, evicting
    /// least recently used layouts beyond it. Three eighths each go to
    /// width-independent lines and to layouts tied to one width, and a
    /// quarter to shaped wrapping paragraphs. The paragraphs of a document being composed are exempt,
    /// so a long file is never reshaped on each edit.
    pub fn set_cache_byte_budget(&mut self, bytes: usize) {
        self.cache_byte_budget = bytes;
        self.cache.set_byte_budget(finished_share(bytes));
        self.unwrapped.set_byte_budget(finished_share(bytes));
        self.shaped.set_byte_budget(shaped_share(bytes));
        if bytes == 0 {
            self.shape_buffers = Layout::new();
            self.strut_font_metrics.clear();
        }
    }

    /// Approximate bytes the layout pools retain now.
    #[must_use]
    pub const fn cache_bytes(&self) -> usize {
        self.cache.bytes() + self.unwrapped.bytes() + self.shaped.bytes()
    }

    /// Queues a host font database change for the current UI thread. Existing
    /// laid-out text remains valid until its next frame's font update.
    pub fn notify_system_fonts_changed() {
        SYSTEM_FONT_REVISION.set(
            SYSTEM_FONT_REVISION
                .get()
                .checked_add(1)
                .expect("system font revision exhausted"),
        );
    }

    #[must_use]
    pub fn has_pending_system_fonts(&self) -> bool {
        self.system_fonts && self.system_font_revision != SYSTEM_FONT_REVISION.get()
    }

    /// Refreshes platform font discovery once per notification batch. Restore
    /// application/local faces before resolving any new text.
    pub fn sync_system_fonts(&mut self) -> bool {
        if !self.has_pending_system_fonts() {
            return false;
        }
        self.system_font_revision = SYSTEM_FONT_REVISION.get();
        self.rebuild_fonts();
        true
    }

    /// Finds the system's fonts again and restores the registered ones.
    fn rebuild_fonts(&mut self) {
        self.font_context = None;
        self.layout_context = LayoutContext::new();
        self.font_handles.clear();
        self.font_instances.clear();
        for font in &self.registered_fonts {
            Self::insert_font(
                font_context(&mut self.font_context, self.system_fonts),
                font.blob.clone(),
                font.alias.as_deref(),
            );
        }
        self.clear_layouts_for_font_change();
    }

    /// Whether fonts were registered with [`register_application_font`]
    /// since this engine last laid out text. Retained layouts measured with
    /// the older fonts are stale.
    #[must_use]
    pub fn has_pending_application_fonts(&self) -> bool {
        APPLICATION_FONTS.with(|fonts| fonts.borrow().len() > self.application_fonts)
    }

    /// Registers thread application fonts added since this engine last laid
    /// out text, returning whether there were any.
    pub fn sync_application_fonts(&mut self) -> bool {
        let pending = APPLICATION_FONTS.with(|fonts| {
            fonts
                .borrow()
                .get(self.application_fonts..)
                .map(<[_]>::to_vec)
                .unwrap_or_default()
        });
        self.application_fonts += pending.len();
        let registered = !pending.is_empty();
        for font in pending {
            self.register_or_replace(font);
        }
        registered
    }

    /// Counts one layout request toward the pools' decay windows.
    fn tick_pools(&mut self) {
        self.cache.tick();
        self.unwrapped.tick();
        self.shaped.tick();
    }

    pub(crate) const fn instance_id(&self) -> u64 {
        self.instance_id
    }

    #[must_use]
    pub const fn font_database_generation(&self) -> u64 {
        self.generation
    }

    /// Registers all faces in a TrueType/OpenType byte buffer with Parley's
    /// Fontique collection. Invalid buffers are harmless: Fontique ignores
    /// them, while the generation still invalidates stale cached layouts.
    pub fn register_font_bytes(&mut self, bytes: impl Into<Vec<u8>>) {
        self.register_font_blob(parley::fontique::Blob::from(bytes.into()), None);
    }

    /// Registers the font under a caller-supplied family name in this engine.
    /// Returns false if the input contained no usable faces.
    pub fn register_font_bytes_as(&mut self, family: &str, bytes: impl Into<Vec<u8>>) -> bool {
        self.register_font_blob(parley::fontique::Blob::from(bytes.into()), Some(family))
    }

    fn register_font_blob(
        &mut self,
        blob: parley::fontique::Blob<u8>,
        alias: Option<&str>,
    ) -> bool {
        self.register_font(ApplicationFont {
            blob,
            alias: alias.map(Arc::from),
            gives_way: false,
        })
    }

    /// Registers `font`, in the place of a default font of its family if there
    /// is one.
    fn register_or_replace(&mut self, font: ApplicationFont) {
        let family = font.alias.clone();
        // One that can't be read replaces nothing.
        if !self.register_font(font) {
            return;
        }
        let default = self.registered_fonts.iter().position(|registered| {
            registered.gives_way
                && registered
                    .alias
                    .as_deref()
                    .zip(family.as_deref())
                    .is_some_and(|(default, family)| default.eq_ignore_ascii_case(family))
        });
        let last = self.registered_fonts.len() - 1;
        if let Some(default) = default.filter(|&default| default != last) {
            // Its place too: the first font is the one for text without a
            // family.
            self.registered_fonts.swap_remove(default);
            self.rebuild_fonts();
        }
    }

    fn register_font(&mut self, font: ApplicationFont) -> bool {
        let inserted = Self::insert_font(
            font_context(&mut self.font_context, self.system_fonts),
            font.blob.clone(),
            font.alias.as_deref(),
        );
        if inserted {
            self.registered_fonts.push(font);
        }
        self.clear_layouts_for_font_change();
        inserted
    }

    fn insert_font(
        context: &mut FontContext,
        blob: parley::fontique::Blob<u8>,
        alias: Option<&str>,
    ) -> bool {
        use parley::fontique::{FontInfoOverride, GenericFamily};

        let collection = &mut context.collection;
        let families: Vec<_> = collection
            .register_fonts(
                blob,
                alias.map(|name| FontInfoOverride {
                    family_name: Some(name),
                    ..FontInfoOverride::default()
                }),
            )
            .into_iter()
            .map(|(family, _)| family)
            .collect();
        for generic in [
            GenericFamily::Serif,
            GenericFamily::SansSerif,
            GenericFamily::Monospace,
            GenericFamily::Cursive,
            GenericFamily::Fantasy,
            GenericFamily::SystemUi,
            GenericFamily::UiSerif,
            GenericFamily::UiSansSerif,
            GenericFamily::UiMonospace,
            GenericFamily::UiRounded,
            GenericFamily::Emoji,
            GenericFamily::Math,
            GenericFamily::FangSong,
        ] {
            if families.is_empty() {
                continue;
            }
            if collection.generic_families(generic).next().is_none() {
                collection.set_generic_families(generic, families.iter().copied());
            } else if cfg!(target_arch = "wasm32") {
                // A page has no system fallback: a later font, such as one
                // loaded for a script the first fonts lack, is only found
                // through the generic families.
                collection.append_generic_families(generic, families.iter().copied());
            }
        }
        !families.is_empty()
    }

    fn clear_layouts_for_font_change(&mut self) {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("font database generation exhausted");
        self.cache.clear();
        self.unwrapped.clear();
        self.shaped.clear();
        self.shape_buffers = Layout::new();
        self.strut_font_metrics.clear();
        self.documents.clear();
        self.retained_documents.clear();
    }

    /// Measures both intrinsic widths from the same shaped paragraph,
    /// without reflowing it into a viewport.
    #[must_use]
    pub fn intrinsic_widths(
        &mut self,
        text: &str,
        style: &TextStyle,
        direction: TextDirection,
    ) -> TextIntrinsicWidths {
        self.intrinsic_widths_rich(text, style, direction, &[], &[])
    }

    /// The same content-width measure for styled runs and inline boxes.
    #[doc(hidden)]
    #[must_use]
    pub fn intrinsic_widths_rich(
        &mut self,
        text: &str,
        style: &TextStyle,
        direction: TextDirection,
        runs: &[StyledTextRun],
        placeholders: &[TextPlaceholder],
    ) -> TextIntrinsicWidths {
        if text.is_empty() {
            return TextIntrinsicWidths { min: 0., max: 0. };
        }
        self.sync_application_fonts();
        // Keep the paragraph's soft word breaks, but never impose a viewport.
        // Inline boxes participate in the same break scan as shaped glyphs.
        debug_assert!(self.placeholders.is_empty());
        // The layout that follows a measurement breaks the same shape, and
        // the other axis or a later pass measures it again.
        let mut key = (runs.is_empty() && placeholders.is_empty())
            .then(|| self.shaping_key(text, style, true, Some(direction)));
        let widths = if let Some(shaped) = key.as_mut().and_then(|key| self.shaped.take(key)) {
            self.diagnostics.shapes_reused += 1;
            let widths = shaped.layout.calculate_content_widths();
            if let Some(key) = key {
                self.shaped.put(key, shaped);
            }
            widths
        } else {
            self.placeholders.extend_from_slice(placeholders);
            let mut layout = self.take_shape_buffers(text);
            self.shape_paragraph(
                &mut layout,
                text,
                style,
                Some(0.),
                Some(direction),
                runs,
                None,
            );
            self.placeholders.clear();
            let widths = layout.calculate_content_widths();
            self.retire_shape(key, layout, None, text);
            widths
        };
        TextIntrinsicWidths {
            min: widths.min,
            max: widths.max,
        }
    }

    pub fn layout(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
        align: TextAlign,
    ) -> Arc<TextLayout> {
        self.layout_with_options(text, style, TextLayoutOptions::new(max_width, align))
    }

    /// Shapes a paragraph whose byte ranges carry their own styles, as Flutter's
    /// `TextSpan` tree does. `runs` should tile `text`; `base` supplies the
    /// paragraph defaults for any byte no run covers. A single-style input takes
    /// the retained path of [`Self::layout_with_options`]. Styled paragraphs are
    /// shaped per call and not retained, because the pool keys on one style.
    pub fn layout_runs_with_options(
        &mut self,
        text: &str,
        runs: &[StyledTextRun],
        options: TextLayoutOptions,
    ) -> Arc<TextLayout> {
        let uniform = runs.windows(2).all(|pair| pair[0].style == pair[1].style);
        if uniform {
            let style = runs
                .first()
                .map(|run| run.style.clone())
                .unwrap_or_default();
            return self.layout_with_options(text, &style, options);
        }
        self.diagnostics.layouts_requested += 1;
        self.sync_application_fonts();
        self.tick_pools();
        let base = runs[0].style.clone();
        Arc::new(self.shape_and_wrap(text, &base, options, runs))
    }

    /// Shapes a rich paragraph that reserves inline boxes, as Flutter's
    /// `ParagraphBuilder.addPlaceholder` does for each `WidgetSpan`. Each
    /// placeholder sits at the U+FFFC its `index` names; the result's
    /// [`TextLayout::placeholders`] reports where each box was placed.
    /// Without placeholders this is [`Self::layout_runs_with_options`].
    pub fn layout_rich_with_options(
        &mut self,
        text: &str,
        runs: &[StyledTextRun],
        placeholders: &[TextPlaceholder],
        options: TextLayoutOptions,
    ) -> Arc<TextLayout> {
        if placeholders.is_empty() || runs.is_empty() {
            return self.layout_runs_with_options(text, runs, options);
        }
        self.diagnostics.layouts_requested += 1;
        self.sync_application_fonts();
        self.tick_pools();
        let base = runs[0].style.clone();
        self.placeholders = placeholders.to_vec();
        let layout = self.shape_and_wrap(text, &base, options, runs);
        self.placeholders.clear();
        Arc::new(layout)
    }

    /// Measures a painter's explicit marker using the same font and paragraph
    /// geometry as every other overflow mode. Custom marker text must not
    /// share a cache entry with the standard U+2026 policy.
    pub(crate) fn layout_rich_with_ellipsis(
        &mut self,
        text: &str,
        base: &TextStyle,
        runs: &[StyledTextRun],
        placeholders: &[TextPlaceholder],
        options: TextLayoutOptions,
        marker: &str,
    ) -> Arc<TextLayout> {
        debug_assert!(!marker.is_empty());
        self.diagnostics.layouts_requested += 1;
        self.sync_application_fonts();
        self.tick_pools();
        debug_assert!(self.placeholders.is_empty());
        self.placeholders.extend_from_slice(placeholders);
        let layout = self.shape_and_wrap_with_ellipsis(text, base, options, runs, marker, true);
        self.placeholders.clear();
        Arc::new(layout)
    }

    /// Resolves a [`StrutStyle`](crate::StrutStyle) against the paragraph's base style into
    /// line metrics, as SkParagraph does: the strut font's ascent and
    /// descent, scaled so they sum to `height * fontSize` when a height is
    /// set (proportionally, or evenly around the font metrics with
    /// [`TextLeadingDistribution::Even`]). Unset fields fall back to the
    /// base style. Additional leading defaults to the resolved font's line gap.
    pub fn resolve_strut(&mut self, strut: &crate::StrutStyle, base: &TextStyle) -> TextStrut {
        let mut style = base.clone();
        style.line_height = None;
        if let Some(family) = &strut.font_family {
            style.family = family.clone();
            style.fallback_families = strut.font_family_fallback.clone();
        }
        if let Some(size) = strut.font_size {
            style.size = size;
        }
        if let Some(weight) = strut.font_weight {
            style.weight = weight;
        }
        if let Some(font_style) = strut.font_style {
            style.style = font_style;
        }
        self.sync_application_fonts();
        let (ascent, descent, font_leading) = self.measure_strut_font_metrics(&style);
        let raw_ascent = ascent;
        let (ascent, descent) = match strut.height {
            Some(height) if ascent + descent > 0. => {
                let total = height * style.size;
                match strut
                    .leading_distribution
                    .or(base.leading_distribution)
                    .unwrap_or(TextLeadingDistribution::Proportional)
                {
                    TextLeadingDistribution::Even => {
                        let leading = (total - (ascent + descent)) / 2.;
                        (ascent + leading, descent + leading)
                    }
                    TextLeadingDistribution::Proportional => (
                        ascent / (ascent + descent) * total,
                        descent / (ascent + descent) * total,
                    ),
                }
            }
            _ => (ascent, descent),
        };
        let half_leading = 0.5
            * strut
                .leading
                .map_or(font_leading, |factor| factor * style.size);
        TextStrut {
            ascent: ascent + half_leading,
            descent: descent + half_leading,
            force: strut.force_strut_height.unwrap_or(false),
            box_ascent: ascent,
            box_descent: descent,
            raw_ascent,
        }
    }

    fn measure_strut_font_metrics(&mut self, style: &TextStyle) -> (f32, f32, f32) {
        const STRUT_FONTS_RETAINED: usize = 16;
        let retain = self.cache_byte_budget != 0;
        let key = retain.then(|| {
            LayoutKey::new(
                "M",
                style,
                TextLayoutOptions::new(None, TextAlign::Start),
                self.generation,
            )
        });
        if let Some(position) = key.as_ref().and_then(|key| {
            self.strut_font_metrics
                .iter()
                .rposition(|(cached, _)| cached == key)
        }) {
            self.diagnostics.strut_font_hits += 1;
            let metrics = self.strut_font_metrics[position].1;
            if position + 1 != self.strut_font_metrics.len() {
                let entry = self.strut_font_metrics.remove(position);
                self.strut_font_metrics.push(entry);
            }
            return metrics;
        }

        self.diagnostics.strut_font_shapes += 1;
        let mut layout = std::mem::take(&mut self.shape_buffers);
        self.shape_paragraph(&mut layout, "M", style, None, None, &[], None);
        layout.break_all_lines(None);
        let metrics = layout
            .lines()
            .find_map(|line| line.runs().next().map(|run| *run.font_metrics()))
            .map_or((style.size, 0., 0.), |metrics| {
                (metrics.ascent, metrics.descent, metrics.leading)
            });
        self.shape_buffers = layout;
        if let Some(key) = key {
            if self.strut_font_metrics.len() == STRUT_FONTS_RETAINED {
                self.strut_font_metrics.remove(0);
            }
            self.strut_font_metrics.push((key.into_owned(), metrics));
        }
        metrics
    }

    /// Shapes a paragraph with retained wrapping and overflow policy.
    pub fn layout_with_options(
        &mut self,
        text: &str,
        style: &TextStyle,
        options: TextLayoutOptions,
    ) -> Arc<TextLayout> {
        self.diagnostics.layouts_requested += 1;
        self.sync_application_fonts();
        self.tick_pools();
        // Documents with hard line breaks compose from retained per-paragraph
        // layouts so editing one paragraph never reshapes the rest. Overflow
        // policies keep the exact monolithic semantics and stay on the
        // whole-string path.
        // With soft wrapping, `Clip` can only trigger on single-line
        // horizontal overflow, which a hard-break document never has; so this
        // route preserves monolithic semantics exactly. Without soft wrapping,
        // `Clip`/`Fade` against a fixed width only cut horizontal overflow to
        // the first line, which `layout_document` applies to the composition.
        // Trimming the first ascent or last descent applies to the whole
        // text, not to each composed paragraph.
        let document = text.contains('\n')
            && !(options.overflow == TextOverflow::Ellipsis && options.max_width.is_some())
            && options.max_lines.is_none()
            && options.height_behavior.apply_height_to_first_ascent
            && options.height_behavior.apply_height_to_last_descent
            && (options.soft_wrap
                || options.overflow == TextOverflow::Visible
                || (options.max_width.is_some()
                    && matches!(options.overflow, TextOverflow::Clip | TextOverflow::Fade)));
        // Composed documents never enter the paragraph pool: each edited
        // version is a new key holding a full copy of the text and of every
        // line, so a pool sized for a long file's paragraphs retained
        // hundreds of stale versions. The few recent compositions kept for
        // prefix carry also return an unchanged document whole.
        if document {
            return self.layout_document(text, style, options);
        }
        self.retained_layout(text, style, options).0
    }

    /// Shapes short-lived display text without looking it up or retaining it
    /// in the paragraph, document, unwrapped or shaped-layout pools. Use this
    /// only for geometry that may contain an intentionally transient secret.
    /// The caller still owns the resulting glyph geometry and its lifetime.
    #[doc(hidden)]
    pub fn layout_ephemeral(
        &mut self,
        text: &str,
        style: &TextStyle,
        options: TextLayoutOptions,
    ) -> Arc<TextLayout> {
        self.diagnostics.layouts_requested += 1;
        self.sync_application_fonts();
        self.tick_pools();
        Arc::new(self.shape_and_wrap_with_ellipsis(text, style, options, &[], "\u{2026}", false))
    }

    /// The retained layout of `text`, shaped on a miss, and whether it was
    /// already retained for this width.
    ///
    /// A single unclipped line whose alignment offset is zero is independent
    /// of the width it was shaped against, as long as it still fits: nothing
    /// wraps and start alignment in a left-to-right paragraph never moves it.
    /// Window resizes and flex measurement give labels new widths every
    /// frame; without the width-free pool each such change reshaped every
    /// label. Such a layout is retained there only: a second entry under its
    /// width copied every label's text and key.
    ///
    /// A wrapped paragraph aligned to its left edge only changes once a word
    /// moves to another line, so it is retained with the range of widths
    /// between those points. Dragging a pane or window edge gives a paragraph
    /// a new width every frame, and most of them move no word.
    fn retained_layout(
        &mut self,
        text: &str,
        style: &TextStyle,
        options: TextLayoutOptions,
    ) -> (Arc<TextLayout>, bool) {
        let fits = |layout: &TextLayout| {
            options
                .max_width
                .is_none_or(|width| layout.metrics.size.width <= width)
        };
        let mut key = LayoutKey::new(text, style, options, self.generation);
        let width = key.width;
        let digest = pool::digest(&key);
        if may_be_width_independent(options) {
            key.width = None;
            let retained = self.unwrapped.get_with(&key, digest, |retained| {
                fits(&retained.layout).then(|| {
                    let same = std::mem::replace(&mut retained.width, width) == width;
                    (retained.layout.clone(), same)
                })
            });
            if let Some((layout, same)) = retained.flatten() {
                if same {
                    self.diagnostics.cache_hits += 1;
                } else {
                    self.diagnostics.cache_misses += 1;
                    self.diagnostics.width_reuses += 1;
                }
                return (layout, same);
            }
            key.width = width;
        }
        // The widths of one text share an entry where its breaks can outlive
        // one, so each request looks in this pool once.
        let may_keep_breaks = may_keep_breaks(options);
        if may_keep_breaks {
            key.width = None;
        }
        let retained = self
            .cache
            .get_with(&key, digest, |retained| retained.find(options.max_width));
        if let Some((layout, same)) = retained.flatten() {
            if same {
                self.diagnostics.cache_hits += 1;
            } else {
                self.diagnostics.cache_misses += 1;
                self.diagnostics.width_reuses += 1;
            }
            return (layout, same);
        }
        self.diagnostics.cache_misses += 1;
        self.same_breaks = None;
        let layout = Arc::new(self.shape_and_wrap(text, style, options, &[]));
        // An ellipsis goes where the width lets it, not where a line breaks.
        let same_breaks = self.same_breaks.take().filter(|_| {
            may_keep_breaks && !(layout.overflowed && options.overflow == TextOverflow::Ellipsis)
        });
        // An overflowing line would fail `fits` on the next request too, so it
        // is kept under its width instead.
        if width_independent(&layout, options) && fits(&layout) {
            key.width = None;
            self.unwrapped.put(
                key,
                WidthFreeLayout {
                    layout: layout.clone(),
                    width,
                },
            );
        } else {
            // A document's paragraphs stay retained past the budget, and one
            // text alone can fill it: neither keeps its earlier widths then.
            let mut layouts = may_keep_breaks
                .then(|| self.cache.take(&mut key))
                .flatten()
                .filter(|kept| self.cache.has_room_beside(kept.retained_bytes(&key)))
                .unwrap_or_default();
            layouts.insert(layout.clone(), options.max_width, same_breaks);
            self.cache.put(key, layouts);
        }
        (layout, false)
    }

    /// The retained layout of one paragraph of a document.
    fn document_paragraph(
        &mut self,
        paragraph: &str,
        style: &TextStyle,
        options: TextLayoutOptions,
    ) -> Arc<TextLayout> {
        let (layout, hit) = self.retained_layout(paragraph, style, options);
        if hit {
            self.diagnostics.parley_layouts_reused += 1;
        } else {
            self.diagnostics.paragraphs_reshaped += 1;
        }
        layout
    }

    /// Whether [`Self::document_paragraph`] can lay out `paragraph` without
    /// shaping it, unless it was retained for widths it doesn't fit now.
    #[cfg(not(target_arch = "wasm32"))]
    fn retains(&self, paragraph: &str, style: &TextStyle, options: TextLayoutOptions) -> bool {
        let key = LayoutKey::new(paragraph, style, options, self.generation);
        let any_width = LayoutKey {
            width: None,
            ..key.clone()
        };
        let kept = if may_keep_breaks(options) {
            &any_width
        } else {
            &key
        };
        self.cache.contains(kept)
            || (may_be_width_independent(options) && self.unwrapped.contains(&any_width))
            || self.shaped.contains(&self.shaping_key(
                paragraph,
                style,
                options.wrap_width().is_some(),
                options.text_direction,
            ))
    }

    /// Grows the retained pool so `paragraphs` fit beside the base pool. A
    /// cyclic scan longer than an LRU's capacity evicts every entry before its
    /// reuse, which made each layout of a long file reshape all of it.
    fn reserve_document(&mut self, paragraphs: usize) {
        self.cache.pin(paragraphs);
        self.unwrapped.pin(paragraphs);
        let required = paragraphs.saturating_add(LAYOUT_CACHE_CAPACITY.get());
        if self.cache.capacity() < required {
            let capacity = required.next_power_of_two();
            self.cache.reserve(capacity);
            self.unwrapped.reserve(capacity);
        }
    }

    /// Composes a multi-paragraph document from per-paragraph retained
    /// layouts. Shaping reuse is exact (paragraph slice == cache key);
    /// assembly copies line data with vertical and byte-range rebasing.
    fn layout_document(
        &mut self,
        text: &str,
        style: &TextStyle,
        options: TextLayoutOptions,
    ) -> Arc<TextLayout> {
        let paragraph_options = TextLayoutOptions {
            max_lines: None,
            overflow: TextOverflow::Visible,
            ..options
        };
        let policy = LayoutKey::new("", style, paragraph_options, self.generation);
        // The router only sends `max_lines: None` here, so the policy and the
        // overflow determine the composition of a text.
        if let Some(index) = self.documents.iter().position(|document| {
            document.policy == policy
                && document.overflow == options.overflow
                && document.text == text
        }) {
            self.diagnostics.cache_hits += 1;
            self.diagnostics.documents_reused += 1;
            let document = self.documents.remove(index);
            let layout = document.layout.clone();
            self.documents.insert(0, document);
            return layout;
        }
        self.diagnostics.documents_composed += 1;
        self.reserve_document(text.bytes().filter(|byte| *byte == b'\n').count() + 1);
        let mut lines: Vec<TextLine> = Vec::new();
        let mut font_runs = Vec::new();
        let mut backgrounds = Vec::new();
        let mut strut_content = Vec::new();
        let mut starts = Vec::new();
        let mut state = ParagraphStart {
            byte: 0,
            line: 0,
            font_run: 0,
            width: 0.,
            natural_width: 0.,
            height: 0.,
            line_height: 0.,
            overflowed: false,
        };
        let mut document_carets = has_join_controls(text).then(Vec::new);
        let suffix = self.carried_suffix(&policy, text);
        // Lines before the first edited paragraph have the same byte offsets
        // and vertical position as last time, so they are carried as-is.
        if document_carets.is_none()
            && let Some((index, carried)) = self.carried_paragraphs(&policy, text)
        {
            let previous = &self.documents[index];
            state = previous.starts[carried];
            lines.extend_from_slice(&previous.lines[..state.line]);
            if let Some(strut) = &previous.layout.strut {
                strut_content.extend_from_slice(&strut.content[..state.line]);
            }
            font_runs.extend_from_slice(&previous.font_runs[..state.font_run]);
            if let Some(retained) = previous.layout.backgrounds.as_deref() {
                let count = retained.partition_point(|rect| rect.line < state.line);
                backgrounds.extend_from_slice(&retained[..count]);
            }
            starts.extend_from_slice(&previous.starts[..carried]);
            self.diagnostics.paragraphs_carried += carried as u64;
        }
        let mut byte_start = state.byte;
        let mut width = state.width;
        let mut natural_width = state.natural_width;
        let mut height = state.height;
        let mut line_height = state.line_height;
        let mut overflowed = state.overflowed;
        let mut ahead = ahead::Ahead::new(self);
        for paragraph in text[byte_start..].split('\n') {
            let paragraph_start = byte_start;
            self.diagnostics.paragraphs_considered += 1;
            starts.push(ParagraphStart {
                byte: byte_start,
                line: lines.len(),
                font_run: font_runs.len(),
                width,
                natural_width,
                height,
                line_height,
                overflowed,
            });
            let paragraph_layout = self.next_paragraph(
                &mut ahead,
                (byte_start, paragraph),
                style,
                paragraph_options,
                || {
                    let mut next = byte_start + paragraph.len() + 1;
                    let rest = text.get(next..).map(|rest| rest.split('\n'));
                    rest.into_iter().flatten().map(move |paragraph| {
                        let start = next;
                        next += paragraph.len() + 1;
                        (start, Cow::Borrowed(paragraph))
                    })
                },
            );
            if let Some(carets) = &mut document_carets {
                let line_start = lines.len();
                let paragraph_carets = paragraph_layout
                    .caret_positions
                    .get_or_init(|| paragraph_layout.derive_caret_positions());
                carets.extend(paragraph_carets.iter().map(|position| TextCaretPosition {
                    offset: position.offset + byte_start,
                    line: position.line + line_start,
                    ..*position
                }));
            }
            // Font-run metadata belongs to the paragraph, not each visual line.
            // Rebase it once even when soft wrapping creates multiple lines.
            for run in paragraph_layout.font_runs.iter() {
                let mut rebased = run.clone();
                rebased.range.start += byte_start;
                rebased.range.end += byte_start;
                font_runs.push(rebased);
            }
            if let Some(spans) = paragraph_layout.backgrounds.as_deref() {
                backgrounds.extend(spans.iter().map(|span| {
                    let mut shifted = *span;
                    shifted.line += lines.len();
                    shifted.rect.origin.y += height;
                    shifted
                }));
            }
            if let Some(strut) = &paragraph_layout.strut {
                strut_content.extend_from_slice(&strut.content);
            }
            for (line_index, line) in paragraph_layout.lines.iter().enumerate() {
                // Exact-size iterators collect straight into `Arc<[T]>` with
                // one allocation; going through a `Vec` copied every line twice.
                let glyphs: Arc<[GlyphPosition]> = line
                    .glyphs
                    .iter()
                    .map(|glyph| {
                        let mut shifted = *glyph;
                        // Stored glyph y is negative parley space; moving the
                        // paragraph down by `height` subtracts from it.
                        shifted.offset.y -= height;
                        // Clusters index the full document string, so caret
                        // and selection mapping stay globally consistent.
                        shifted.cluster += byte_start as u32;
                        shifted
                    })
                    .collect();
                // Typing moves the bytes below the edit but rarely their
                // height: an unchanged paragraph there keeps its runs.
                let shifted_runs = suffix
                    .as_ref()
                    .and_then(|suffix| suffix.runs(paragraph_start, height, line_index))
                    .unwrap_or_else(|| {
                        line.runs
                            .iter()
                            .map(|run| {
                                let mut shifted = (**run).clone();
                                shifted.origin.y += height;
                                Arc::new(shifted)
                            })
                            .collect()
                    });
                lines.push(TextLine {
                    runs: shifted_runs,
                    glyphs,
                    clusters: line
                        .clusters
                        .iter()
                        .map(|span| span.shifted(byte_start as u32))
                        .collect(),
                    width: line.width,
                    visible_advance: line.visible_advance,
                    hanging_advance: line.hanging_advance,
                    offset: line.offset,
                    top: line.top + height,
                    baseline: line.baseline + height,
                    ascent: line.ascent,
                    descent: line.descent,
                    unscaled_ascent: line.unscaled_ascent,
                    height: line.height,
                    start: line.start + byte_start,
                    caret_end: line.caret_end + byte_start,
                    end: line.end + byte_start,
                });
            }
            width = width.max(paragraph_layout.metrics.size.width);
            natural_width = natural_width.max(paragraph_layout.natural_width);
            height += paragraph_layout.metrics.size.height;
            line_height = paragraph_layout.metrics.line_height;
            overflowed |= paragraph_layout.overflowed;
            byte_start += paragraph.len() + 1; // include the hard break
        }
        if lines.is_empty() {
            lines.push(TextLine {
                runs: Arc::default(),
                glyphs: Arc::default(),
                clusters: Arc::default(),
                width: 0.,
                visible_advance: 0.,
                hanging_advance: 0.,
                offset: 0.,
                top: 0.,
                baseline: 0.,
                ascent: 0.,
                descent: 0.,
                unscaled_ascent: 0.,
                height: 0.,
                start: 0,
                caret_end: 0,
                end: 0,
            });
        }
        let baseline = lines[0].baseline;
        let lines: Arc<[TextLine]> = lines.into();
        let font_runs: Arc<[FontRunDebug]> = font_runs.into();
        let layout = TextLayout {
            lines: lines.clone(),
            metrics: TextMetrics {
                size: Size::new(width, height),
                baseline,
                line_height,
            },
            font_runs: font_runs.clone(),
            font_run_index: OnceLock::new(),
            retained_source_end: text.len(),
            natural_width,
            caret_positions: document_carets
                .map(|carets| OnceLock::from(Arc::from(carets)))
                .unwrap_or_default(),
            line_carets: OnceLock::new(),
            overflowed,
            color_runs: Arc::default(),
            backgrounds: (!backgrounds.is_empty()).then(|| backgrounds.into()),
            placeholders: Arc::default(),
            discretionary_advances: None,
            strut: options.strut.map(|strut| {
                Box::new(StrutLines {
                    strut,
                    content: strut_content.into(),
                })
            }),
            selection_run_heights: selection_run_heights(text, style, &[], options.height_behavior),
        };
        // Same horizontal-overflow policy as `shape_and_wrap` for unwrapped
        // text; the router only sends clipping overflows here.
        let horizontal_overflow = !options.soft_wrap
            && options.overflow != TextOverflow::Visible
            && options.max_width.is_some_and(|max| width > max);
        let layout = Arc::new(if horizontal_overflow {
            clipped_layout(layout, 1)
        } else {
            layout
        });
        self.documents.truncate(COMPOSED_DOCUMENTS - 1);
        self.documents.insert(
            0,
            ComposedDocument {
                policy: policy.into_owned(),
                overflow: options.overflow,
                text: text.to_owned(),
                lines,
                font_runs,
                starts: starts.into(),
                layout: layout.clone(),
            },
        );
        layout
    }

    /// The latest retained composition sharing `policy`, as the source of the
    /// unchanged paragraphs that end `text`; see [`CarriedSuffix`].
    fn carried_suffix(&self, policy: &LayoutKey<'_>, text: &str) -> Option<CarriedSuffix> {
        let previous = self
            .documents
            .iter()
            .find(|document| document.policy == *policy)?;
        let suffix = crate::rope::common_suffix_len(previous.text.as_bytes(), text.as_bytes());
        // The hard break before a carried paragraph must be unchanged too.
        let from = text.len() - suffix + 1;
        (from <= text.len()).then(|| CarriedSuffix {
            lines: previous.lines.clone(),
            starts: previous.starts.clone(),
            from,
            moved: text.len() as isize - previous.text.len() as isize,
        })
    }

    /// The retained composition sharing `policy` that carries the most
    /// leading paragraphs into `text`, and how many it carries. Paragraph
    /// `k` and everything before it are unchanged when the common byte
    /// prefix reaches the start of paragraph `k`.
    fn carried_paragraphs(&self, policy: &LayoutKey<'_>, text: &str) -> Option<(usize, usize)> {
        self.documents
            .iter()
            .enumerate()
            .filter(|(_, document)| document.policy == *policy)
            .map(|(index, document)| {
                let prefix =
                    crate::rope::common_prefix_len(document.text.as_bytes(), text.as_bytes());
                let carried = document
                    .starts
                    .partition_point(|start| start.byte <= prefix)
                    .saturating_sub(1);
                (index, carried)
            })
            .filter(|(_, carried)| *carried > 0)
            .max_by_key(|(_, carried)| *carried)
    }

    fn font_stack(style: &TextStyle) -> parley::FontFamily<'_> {
        // Every shape resolves its families, and most styles name just one.
        // Pass it as it is instead of writing a CSS list for Parley to parse
        // back. A quote in a name keeps the list, which reads it its own way.
        if style.fallback_families.is_empty()
            && let Some(family) = parley_family(&style.family)
        {
            return parley::FontFamily::Single(family);
        }
        // Name a longer stack one by one too. Only a name Parley could not
        // read back from a quoted list entry needs the list.
        let families = std::iter::once(&style.family).chain(style.fallback_families.iter());
        if let Some(names) = families.map(parley_family).collect::<Option<Vec<_>>>() {
            return parley::FontFamily::List(names.into());
        }
        let mut stack = String::new();
        push_family_name(&mut stack, &style.family);
        for family in style.fallback_families.iter() {
            stack.push_str(", ");
            push_family_name(&mut stack, family);
        }
        parley::FontFamily::Source(stack.into())
    }

    fn shape_and_wrap(
        &mut self,
        text: &str,
        style: &TextStyle,
        options: TextLayoutOptions,
        runs: &[StyledTextRun],
    ) -> TextLayout {
        self.shape_and_wrap_with_ellipsis(text, style, options, runs, "\u{2026}", true)
    }

    fn shape_and_wrap_with_ellipsis(
        &mut self,
        text: &str,
        style: &TextStyle,
        options: TextLayoutOptions,
        runs: &[StyledTextRun],
        marker: &str,
        retain_shaping: bool,
    ) -> TextLayout {
        // Without an explicit cap Flutter's ellipsis does not introduce
        // soft breaks. Preserve hard lines up through the first line that
        // cannot fit, and ellipsize that line rather than wrapping it.
        let unlimited_ellipsis = options.max_lines.is_none()
            && options.overflow == TextOverflow::Ellipsis
            && options.max_width.is_some();
        let options = if unlimited_ellipsis {
            options.soft_wrap(false)
        } else {
            options
        };
        let layout = self.shape_raw(text, style, options, runs, retain_shaping);
        let first_overwide = options
            .max_width
            .filter(|_| unlimited_ellipsis)
            .and_then(|width| layout.lines.iter().position(|line| line.width > width));
        let horizontal_overflow = if unlimited_ellipsis {
            first_overwide.is_some()
        } else {
            !options.soft_wrap
                && options
                    .max_width
                    .is_some_and(|width| layout.metrics.size.width > width)
        };
        let line_limit = options.max_lines.or_else(|| {
            first_overwide
                .map(|index| index + 1)
                .or_else(|| horizontal_overflow.then_some(1))
        });
        let line_overflow =
            layout.overflowed || line_limit.is_some_and(|limit| layout.lines.len() > limit);
        if (!horizontal_overflow && !line_overflow) || options.overflow == TextOverflow::Visible {
            return layout;
        }

        let limit = line_limit.unwrap_or(layout.lines.len());
        match options.overflow {
            TextOverflow::Visible => layout,
            TextOverflow::Clip | TextOverflow::Fade => clipped_layout(layout, limit),
            TextOverflow::Ellipsis => self.ellipsized_layout(
                text,
                style,
                options,
                limit,
                runs,
                &layout,
                marker,
                retain_shaping,
            ),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "pass the current source, layout and marker without allocating another descriptor"
    )]
    fn ellipsized_layout(
        &mut self,
        text: &str,
        style: &TextStyle,
        options: TextLayoutOptions,
        limit: usize,
        runs: &[StyledTextRun],
        initial: &TextLayout,
        marker: &str,
        retain_shaping: bool,
    ) -> TextLayout {
        if limit == 0 {
            let options = options.soft_wrap(false);
            let empty = clipped_layout(self.shape_raw("", style, options, &[], retain_shaping), 0);
            return TextLayout {
                natural_width: initial.natural_width,
                ..empty
            };
        }
        let last_line = initial.lines.get(limit - 1);
        let start = last_line.map_or(0, |line| line.start);
        let mut end = last_line.map_or(start, |line| line.caret_end.min(text.len()));
        if !options.soft_wrap
            && let (Some(line), Some(width)) = (last_line, options.max_width)
            && line.width > width
        {
            // A line cap doesn't bound the length of an unwrapped line.
            // Start at the measured prefix so the hidden tail is never
            // reshaped one grapheme at a time.
            end = end.min(fitting_source_end(line, width));
        }
        let boundaries: Vec<_> = GraphemeClusterSegmenter::new()
            .segment_str(text)
            .take_while(|&boundary| boundary <= end)
            .filter(|&boundary| boundary >= start)
            .collect();
        let mut candidate = String::with_capacity(end + marker.len());
        let mut shaped = if retain_shaping {
            self.take_shape_buffers(text)
        } else {
            Layout::new()
        };

        for end in boundaries.into_iter().rev() {
            candidate.clear();
            candidate.push_str(&text[..end]);
            candidate.push_str(marker);
            // The ellipsis always enters Parley as source text and is shaped
            // with the selected/fallback font stack, never appended as a raw
            // renderer glyph or a byte-truncated source suffix.
            let clipped_runs = clip_runs(runs, end, candidate.len());
            self.diagnostics.ellipsis_candidates_shaped += 1;
            self.shape_paragraph(
                &mut shaped,
                &candidate,
                style,
                options.wrap_width(),
                options.text_direction,
                &clipped_runs,
                (end != 0).then_some(end),
            );
            self.break_and_align(&mut shaped, options);
            // Most labels reject a candidate or two before one fits. Parley's
            // lines tell which, so only the kept one becomes a layout.
            let fits_width = options.max_width.is_none_or(|width| {
                shaped
                    .lines()
                    .all(|line| line.metrics().advance <= width + f32::EPSILON)
            });
            if shaped.len() <= limit && fits_width {
                let layout =
                    self.finish_layout(&shaped, &candidate, style, options, &clipped_runs, limit);
                if retain_shaping {
                    self.retire_shape(None, shaped, None, text);
                }
                return TextLayout {
                    overflowed: true,
                    retained_source_end: end,
                    natural_width: initial.natural_width,
                    ..layout
                };
            }
        }

        // Even the mark is too wide. Leave the final line empty instead
        // of forwarding an out-of-bounds glyph to painting and selection.
        let clipped_runs = clip_runs(runs, start, start);
        TextLayout {
            overflowed: true,
            retained_source_end: start,
            natural_width: initial.natural_width,
            ..self.shape_raw(
                &text[..start],
                style,
                options,
                &clipped_runs,
                retain_shaping,
            )
        }
    }

    /// The buffers to shape `text` into; see [`Self::retire_shape`].
    fn take_shape_buffers(&mut self, text: &str) -> Layout<()> {
        if text.len() <= RECYCLED_SHAPE_BYTES {
            std::mem::take(&mut self.shape_buffers)
        } else {
            Layout::new()
        }
    }

    /// Retains the shape of `text` under `key`, if any, and the buffers it is
    /// in for the next label: that is shaped only to be translated, and Parley
    /// fills about a dozen vectors on the way.
    ///
    /// The buffers still hold the glyphs of `text`, so a transient secret
    /// must not end up here.
    fn retire_shape(
        &mut self,
        key: Option<LayoutKey<'_>>,
        layout: Layout<()>,
        natural_width: Option<f32>,
        text: &str,
    ) {
        if text.len() > RECYCLED_SHAPE_BYTES {
            if let Some(key) = key {
                self.shaped.put(
                    key,
                    ShapedParagraph {
                        layout,
                        natural_width,
                    },
                );
            }
            return;
        }
        if let Some(key) = key {
            self.shaped.put(
                key,
                ShapedParagraph {
                    layout: layout.clone(),
                    natural_width,
                },
            );
        }
        self.shape_buffers = layout;
    }

    /// Shapes `text` into an unbroken Parley layout, replacing `layout`.
    #[expect(
        clippy::too_many_arguments,
        reason = "the source, its style and the shaping policy, with the buffers to fill"
    )]
    fn shape_paragraph(
        &mut self,
        layout: &mut Layout<()>,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
        text_direction: Option<TextDirection>,
        runs: &[StyledTextRun],
        shaping_boundary: Option<usize>,
    ) {
        // Unquantized: Parley's quantization rounds ascent and descent
        // separately, which moves the baseline off the font's exact ascent.
        // `snap_line_boxes` rounds each line box height afterwards, as
        // SkParagraph does, and keeps the baseline unrounded.
        // Placeholders shape as zero-width characters at their own byte
        // offsets; their inline boxes carry the advance and height.
        // Each box's Parley id is its position in `self.placeholders`.
        let mut boxes = placeholders_in(text, &self.placeholders).peekable();
        let has_boxes = boxes.peek().is_some();
        let shaped_text;
        let text = if !has_boxes {
            text
        } else {
            shaped_text = shaped_placeholder_text(text, &self.placeholders);
            shaped_text.as_str()
        };
        let mut builder = self.layout_context.ranged_builder(
            font_context(&mut self.font_context, self.system_fonts),
            text,
            1.0,
            false,
        );
        builder.set_base_direction(match text_direction {
            Some(TextDirection::Ltr) => BaseDirection::Ltr,
            Some(TextDirection::Rtl) => BaseDirection::Rtl,
            None => BaseDirection::Auto,
        });
        // Ranged builders retain the source text; this restores the previous
        // hanging-space policy without collapsing any source characters.
        builder.push_default(StyleProperty::WhiteSpaceCollapse(
            parley::WhiteSpaceCollapse::Collapse,
        ));
        if max_width.is_none() {
            builder.push_default(StyleProperty::TextWrapMode(parley::TextWrapMode::NoWrap));
        } else {
            // Flutter paragraphs fall back to a shaped-cluster break when
            // a word is too long for an otherwise empty line. Keep the
            // normal break opportunities and intrinsic word widths.
            builder.push_default(StyleProperty::OverflowWrap(parley::OverflowWrap::BreakWord));
        }
        for_each_style_property(style, None, |property| builder.push_default(property));
        if runs.len() > 1 && !has_boxes {
            // Parley treats the ranged builder's root style as a CSS strut
            // on every line. A Flutter paragraph instead measures the runs
            // that actually occur on each line, then applies only the
            // caller's optional Flutter strut. Keep the base properties
            // on uncovered text, but give the synthetic root no extents.
            builder.push_default(StyleProperty::FontSize(0.));
            builder.push_default(StyleProperty::LineHeight(parley::LineHeight::Absolute(0.)));
            builder.push(StyleProperty::FontSize(style.size.max(0.)), ..);
            let line_height = style
                .line_height
                .and_then(|height| height.to_parley(style.size))
                .unwrap_or(parley::LineHeight::MetricsRelative(1.));
            builder.push(StyleProperty::LineHeight(line_height), ..);
        }
        // Each styled run overrides the paragraph defaults over its own bytes,
        // so per-span size, weight, family and line height shape and measure
        // as Flutter's `TextSpan` tree does. Runs do not overlap, so what a
        // run shares with the paragraph is in effect already.
        for run in runs {
            for_each_style_property(&run.style, Some(style), |property| {
                builder.push(property, run.range.clone());
            });
        }
        #[cfg(incular_host_segmentation)]
        for range in crate::host_segmentation::dictionary_line_breaks(text) {
            builder.push(StyleProperty::LineBreak(parley::LineBreak::Anywhere), range);
        }
        for (position, placeholder) in boxes {
            builder.push_inline_box(InlineBox {
                id: position as u64,
                ..inline_box(placeholder)
            });
        }

        if let Some(index) = shaping_boundary {
            // Parley itemizes at inline boxes. An out-of-flow, zero-sized
            // box separates source and marker shaping without adding a glyph,
            // spacing, a source byte, or public placeholder geometry.
            builder.push_inline_box(InlineBox {
                id: u64::MAX,
                kind: parley::InlineBoxKind::OutOfFlow,
                index,
                width: 0.,
                height: 0.,
                baseline: None,
                vertical_align: parley::VerticalAlign::BASELINE,
            });
        }

        builder.build_into(layout, text);
        self.shaped_bytes += text.len() as u64;
    }

    /// Shapes, breaks and translates `text`. Lines beyond the line limit may
    /// be left out, which marks the layout as overflowed; the caller applies
    /// the limit and the overflow policy.
    fn shape_raw(
        &mut self,
        text: &str,
        style: &TextStyle,
        options: TextLayoutOptions,
        runs: &[StyledTextRun],
        retain_shaping: bool,
    ) -> TextLayout {
        let wrap_width = options.wrap_width();
        // Shaping does not depend on the wrap width; only line breaking and
        // alignment do. A wrapping paragraph keeps its shaped layout so a new
        // width re-breaks it instead of shaping it again.
        // Do not even construct a key for transient or styled input.
        // The key owns text and should never receive an ephemeral character.
        let mut shaping_key = (retain_shaping && runs.is_empty() && self.placeholders.is_empty())
            .then(|| self.shaping_key(text, style, wrap_width.is_some(), options.text_direction));
        let reused = shaping_key.as_mut().and_then(|key| self.shaped.take(key));
        let fresh = reused.is_none();
        let (mut layout, natural_width) = if let Some(shaped) = reused {
            self.diagnostics.shapes_reused += 1;
            (shaped.layout, shaped.natural_width)
        } else {
            let mut layout = if retain_shaping {
                self.take_shape_buffers(text)
            } else {
                Layout::new()
            };
            self.shape_paragraph(
                &mut layout,
                text,
                style,
                wrap_width,
                options.text_direction,
                runs,
                None,
            );
            (layout, None)
        };
        self.break_and_align(&mut layout, options);
        let line_limit = options.hidden_beyond().unwrap_or(usize::MAX);
        let mut translated = self.finish_layout(&layout, text, style, options, runs, line_limit);
        translated.overflowed = layout.len() > line_limit;
        let several = layout.len() > 1;
        let wraps = wrap_width.is_some() && several;
        self.same_breaks = wrap_width
            .filter(|_| wraps && runs.is_empty() && may_keep_breaks(options))
            .and_then(|width| {
                // Negative spacing can move a line's end back over a word.
                let grows = style.letter_spacing >= 0. && effective_word_spacing(style) >= 0.;
                grows
                    .then(|| same_breaks(&layout, text))
                    .flatten()
                    .filter(|widths| widths.contains(&width))
            });
        translated.natural_width = match natural_width {
            Some(width) if wraps => width,
            // Shaping measures the empty paragraph's font with a space.
            _ if text.is_empty() => 0.,
            _ => {
                // Only soft breaks separate these lines from the natural
                // ones, so breaking the shaped paragraph once more without a
                // width measures what shaping it again unwrapped would.
                if wraps {
                    layout.break_all_lines(None);
                }
                layout
                    .lines()
                    .map(|line| line.metrics().advance)
                    .fold(0., f32::max)
            }
        };
        let natural_width = Some(translated.natural_width);
        let key = shaping_key.filter(|_| several);
        if fresh && retain_shaping {
            self.retire_shape(key, layout, natural_width, text);
        } else if let Some(key) = key {
            self.shaped.put(
                key,
                ShapedParagraph {
                    layout,
                    natural_width,
                },
            );
        }
        translated
    }

    /// The key of a shaped paragraph: everything shaping reads, which leaves
    /// out the width, but not whether there is one to wrap at.
    fn shaping_key<'a>(
        &self,
        text: &'a str,
        style: &'a TextStyle,
        wraps: bool,
        text_direction: Option<TextDirection>,
    ) -> LayoutKey<'a> {
        LayoutKey::new(
            text,
            style,
            TextLayoutOptions {
                max_width: wraps.then_some(1.),
                align: TextAlign::Start,
                text_direction,
                soft_wrap: true,
                max_lines: None,
                overflow: TextOverflow::Visible,
                height_behavior: TextHeightBehavior::default(),
                strut: None,
            },
            self.generation,
        )
    }

    /// Breaks a shaped paragraph into the lines `options` ask for.
    fn break_and_align(&self, layout: &mut Layout<()>, options: TextLayoutOptions) {
        // Alignment resolves against the measured width even when the text
        // does not wrap: single-line content otherwise ignores alignment
        // because the wrap width is empty.
        let break_and_align = |layout: &mut Layout<()>| {
            layout.break_all_lines(options.max_width);
            layout.align(
                match options.align {
                    TextAlign::Start => Alignment::Start,
                    TextAlign::Center => Alignment::Center,
                    TextAlign::End => Alignment::End,
                    TextAlign::Justify => Alignment::Justify,
                    TextAlign::Left => Alignment::Left,
                    TextAlign::Right => Alignment::Right,
                },
                AlignmentOptions::default(),
            );
        };
        break_and_align(layout);
        // A middle placeholder is centred on its font's metrics, which are
        // known only once the paragraph is shaped.
        if !self.placeholders.is_empty() && center_middle_boxes(layout, &self.placeholders) {
            break_and_align(layout);
        }
    }

    /// Translates the first `line_limit` lines of a broken paragraph and
    /// applies its line box policies. The caller sets its natural width.
    fn finish_layout(
        &mut self,
        layout: &Layout<()>,
        text: &str,
        style: &TextStyle,
        options: TextLayoutOptions,
        runs: &[StyledTextRun],
        line_limit: usize,
    ) -> TextLayout {
        let TextLayoutOptions {
            align,
            height_behavior,
            strut,
            ..
        } = options;
        let mut translated = self.translate_layout(layout, text, line_limit);
        translated.selection_run_heights =
            selection_run_heights(text, style, runs, height_behavior);
        translated.color_runs = color_runs(runs);
        let mut boxes = line_boxes(layout);
        boxes.truncate(translated.lines.len());
        translated.strut = strut.map(|strut| {
            let content = if translated.placeholders.is_empty() {
                boxes
                    .iter()
                    .map(|line| (line.baseline - line.top, line.bottom - line.baseline))
                    .collect()
            } else {
                Box::default()
            };
            Box::new(StrutLines { strut, content })
        });
        if matches!(
            style.line_height,
            Some(LineHeight::Multiplier(_) | LineHeight::Absolute(_))
        ) {
            apply_height_behavior(
                &mut boxes,
                layout,
                height_behavior,
                style.leading_distribution,
            );
        }
        if !translated.placeholders.is_empty() {
            fit_bottom_aligned_placeholder_lines(layout, text, &self.placeholders, &mut boxes);
        }
        if let Some(strut) = strut {
            apply_strut(&mut boxes, strut);
        }
        snap_line_boxes(&mut translated, &boxes);
        if strut.is_some() {
            // Consumers use this for minimum line counts and viewport
            // height. Do not let pre-strut fallback font metrics undo a
            // forced strut (or an enlarged non-forced strut).
            translated.metrics.line_height = translated.lines[0].height;
        }
        if !text.is_empty() {
            translated.backgrounds =
                text_backgrounds(layout, &translated.lines, style, runs, height_behavior);
        }
        if text.is_empty() {
            // Parley uses an internal space to obtain empty-paragraph font
            // metrics. That space must not become a visible advance or move
            // the editor's caret away from the empty aligned paragraph edge.
            let width = options.max_width.unwrap_or(0.0).max(0.0);
            let offset = match (align, layout.is_rtl()) {
                (TextAlign::Right, _)
                | (TextAlign::Start | TextAlign::Justify, true)
                | (TextAlign::End, false) => width,
                (TextAlign::Center, _) => width * 0.5,
                _ => 0.0,
            };
            for line in Arc::make_mut(&mut translated.lines) {
                line.runs = Arc::default();
                line.glyphs = Arc::default();
                line.clusters = Arc::default();
                line.width = 0.0;
                line.visible_advance = 0.;
                line.offset = offset;
            }
            translated.metrics.size.width = 0.0;
        }
        translated
    }

    fn font_handle_for(&mut self, font: &parley::FontData) -> FontHandle {
        font_handle(self, font)
    }

    /// The handle of `face` at the normalized `coordinates`, which are not
    /// all zero. The runs of one instance share its location, so a label in a
    /// variable font does not allocate one, and the glyph caches recognize it
    /// without comparing coordinates.
    fn font_instance(&mut self, face: FontHandle, coordinates: &[i16]) -> FontHandle {
        let end = coordinates.iter().rposition(|&value| value != 0);
        let coordinates = &coordinates[..end.map_or(0, |end| end + 1)];
        let known = self.font_instances.iter().position(|known| {
            known.id() == face.id() && known.location().coordinates() == coordinates
        });
        if let Some(index) = known {
            self.font_instances[..=index].rotate_right(1);
        } else {
            let location = incular_assets::FontLocation::from_normalized_coordinates(coordinates);
            self.font_instances.truncate(FONT_INSTANCES - 1);
            self.font_instances.insert(0, face.with_location(location));
        }
        self.font_instances[0].clone()
    }

    fn translate_layout(
        &mut self,
        layout: &Layout<()>,
        text: &str,
        line_limit: usize,
    ) -> TextLayout {
        // Most layouts are one line in one font. Collect the pieces that are
        // copied into shared slices inline, so such a label allocates only
        // what it retains.
        let mut lines =
            smallvec::SmallVec::<[TextLine; 1]>::with_capacity(layout.len().min(line_limit));
        let mut font_runs = smallvec::SmallVec::<[FontRunDebug; 2]>::new();
        let mut runs = smallvec::SmallVec::<[Arc<GlyphRun>; 4]>::new();
        // A line rarely falls back to more than a few fonts: a short list
        // counts them without a hash table per layout.
        let mut used_fonts = smallvec::SmallVec::<[FontId; 4]>::new();
        // First glyph run decides the primary font; resolve its handle before
        // the mutable translation loop so borrowck stays trivial.
        let primary_handle = layout
            .lines()
            .flat_map(|line| line.runs())
            .next()
            .map(|run| self.font_handle_for(run.font()));
        let primary = primary_handle.as_ref().map(FontHandle::id);

        let mut placeholders = Vec::new();
        // Source cluster start of each glyph, in each run's visual glyph order,
        // recorded by the cluster walk and reused across lines.
        let mut glyph_clusters = smallvec::SmallVec::<[u32; 16]>::new();
        // Keep short labels inline and reuse spilled storage across runs.
        // Only the immutable glyph slice escapes into the retained layout.
        let mut positions = smallvec::SmallVec::<[GlyphPosition; 16]>::new();
        let mut clusters = LineClusters::default();
        for (line_index, line) in layout.lines().take(line_limit).enumerate() {
            let metrics = line.metrics();
            let range = line.text_range();
            // Separators with fractional advances can round up the full
            // line before subtraction, losing a bit of the visible prefix.
            // For such suffixes accumulate the original cluster advances
            // separately, without touching the whitespace or its carets.
            let precise_end = (metrics.hanging_advance > 0.)
                .then(|| text.get(range.clone()))
                .flatten()
                .and_then(|source| {
                    let content = source.trim_end_matches(hangs_at_flutter_line_end);
                    source[content.len()..]
                        .chars()
                        .any(is_breakable_unicode_separator)
                        .then_some(range.start + content.len())
                });
            // Inline boxes in visual order. Cluster advances skip them, so
            // the cluster walk below steps over each box it reaches. Walking
            // the items positions every glyph run, so skip it without boxes.
            let mut line_boxes: Vec<TextPlaceholderBox> = if self.placeholders.is_empty() {
                Vec::new()
            } else {
                line.items()
                    .filter_map(|item| match item {
                        // Parley box ids are positions in `self.placeholders`.
                        PositionedLayoutItem::InlineBox(placed) => {
                            let source = self.placeholders.get(usize::try_from(placed.id).ok()?)?;
                            Some(TextPlaceholderBox {
                                id: source.id,
                                index: source.index,
                                rect: Rect::from_origin_size(
                                    Offset::new(placed.x, placed.y),
                                    Size::new(placed.width, placed.height),
                                ),
                                line: line_index,
                            })
                        }
                        PositionedLayoutItem::GlyphRun(_) => None,
                    })
                    .collect()
            };
            line_boxes.compact_sort_by(|a, b| a.rect.origin.x.total_cmp(&b.rect.origin.x));
            let range = if range.start > range.end && !line_boxes.is_empty() {
                // Parley has no glyph byte range on a line made entirely of
                // boxes. Use the actual object replacement characters in
                // source order, not the empty-line sentinel.
                let start = line_boxes.iter().map(|slot| slot.index).min().unwrap();
                let end = line_boxes.iter().map(|slot| slot.index).max().unwrap()
                    + PLACEHOLDER_CHAR.len_utf8();
                start..end
            } else {
                range
            };
            let mut precise_advance: f64 = precise_end.map_or(0., |end| {
                line_boxes
                    .iter()
                    .filter(|placed| placed.index < end)
                    .map(|placed| f64::from(placed.rect.size.width))
                    .sum()
            });
            let mut next_box = 0;
            let mut glyphs = Vec::new();
            let mut caret_end = range.start;
            // Walk Parley's visual cluster advances once for the whole line.
            // This is the same cell geometry Parley uses for hit testing and
            // accounts for per-cluster spacing and justified advances. A
            // source cluster can be split across font/style glyph runs, so
            // merge duplicate byte ranges into one logical span and caret
            // pair here rather than deriving cells separately per glyph run.
            clusters.clear();
            let mut cluster_x = metrics.offset;
            glyph_clusters.clear();
            for run in line.runs() {
                clusters.start_run();
                let rtl = run.is_rtl();
                for cluster in run.visual_clusters() {
                    let cluster_range = cluster.text_range();
                    // Step over the inline boxes placed before this cluster.
                    // The cluster right after a box is its placeholder's
                    // character, whose caret cell spans the box.
                    let mut current_box = None;
                    while let Some(placed) = line_boxes.get(next_box)
                        && placed.rect.origin.x <= cluster_x + 0.01
                    {
                        cluster_x = placed.rect.origin.x + placed.rect.size.width;
                        next_box += 1;
                        if placed.index == cluster_range.start {
                            // The next box may touch this one. Leave it for its
                            // own U+FFFC rather than absorbing a chain of boxes
                            // into this single cluster's caret and selection.
                            current_box = Some(placed.rect);
                            break;
                        }
                    }
                    if let Some(rect) = current_box {
                        let start = cluster_range.start as u32;
                        glyph_clusters.extend(cluster.glyphs().map(|_| start));
                        caret_end = caret_end.max(cluster_range.end);
                        clusters.insert(ClusterPosition {
                            range: cluster_range,
                            left: rect.origin.x,
                            right: rect.origin.x + rect.size.width,
                            rtl,
                            ligature_start: false,
                            ligature_continuation: false,
                        });
                        continue;
                    }
                    // Invisible continuation clusters still own source bytes.
                    // Keep the logical line endpoint through their ranges so
                    // a final ligature component does not lose its caret stop.
                    caret_end = caret_end.max(cluster_range.end);
                    let advance = cluster.advance();
                    if precise_end.is_some_and(|end| cluster_range.start < end) {
                        precise_advance += f64::from(advance);
                    }
                    let edge = cluster_x + advance;
                    let ligature_start = cluster.is_ligature_start();
                    let ligature_continuation = cluster.is_ligature_continuation();
                    let mut cluster_glyphs = cluster.glyphs();
                    let Some(first_glyph) = cluster_glyphs.next() else {
                        // A shaping cluster can carry advance for an
                        // invisible continuation. Ligature components remain
                        // part of the start cluster's selectable range, while
                        // standalone join controls have no visible selection
                        // geometry of their own.
                        let is_join_control =
                            text.get(cluster_range.clone()).is_some_and(|component| {
                                !component.is_empty()
                                    && component.chars().all(|character| {
                                        matches!(character, '\u{200C}' | '\u{200D}')
                                    })
                            });
                        if ligature_continuation && !is_join_control {
                            let position = ClusterPosition {
                                range: cluster_range.clone(),
                                left: cluster_x.min(edge),
                                right: cluster_x.max(edge),
                                rtl,
                                ligature_start,
                                ligature_continuation,
                            };
                            clusters.insert(position);
                        }
                        cluster_x = edge;
                        continue;
                    };
                    // Glyph 0 is the font's "missing glyph" box. A cluster
                    // without glyphs has none, so the check rides along with
                    // the advance sum instead of walking the glyphs again.
                    let mut missing_glyph = false;
                    let start = cluster_range.start as u32;
                    let glyph_advance = std::iter::once(first_glyph)
                        .chain(cluster_glyphs)
                        .map(|glyph| {
                            missing_glyph |= glyph.id == 0;
                            glyph_clusters.push(start);
                            glyph.advance
                        })
                        .sum::<f32>();
                    if missing_glyph && let Some(source) = text.get(cluster_range.clone()) {
                        note_missing_characters(source);
                    }
                    // Ligature components can share a larger glyph advance
                    // than their divided cluster advances; retain the glyph's
                    // full cell so no caret or selection edge lands inside
                    // that ligature. Justification and letter spacing can
                    // also grow the cluster cell beyond its raw glyphs.
                    let visible_edge = cluster_x + cluster.advance().max(glyph_advance);
                    let left = cluster_x.min(visible_edge);
                    let right = cluster_x.max(visible_edge);
                    let position = ClusterPosition {
                        range: cluster_range.clone(),
                        left,
                        right,
                        rtl,
                        ligature_start,
                        ligature_continuation,
                    };
                    clusters.insert(position);
                    cluster_x = edge;
                }
            }
            // Both Parley walks visit the same line items in visual order.
            // Positioned runs split at style boundaries, but preserve glyph
            // order within and across runs. Boxes and glyphless components
            // consume no entries, so one cursor suffices for the whole line.
            let mut starts = glyph_clusters.iter().copied();
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(parley_run) = item else {
                    continue;
                };
                let run = parley_run.run();
                let coords = run.normalized_coords();
                let mut font = self.font_handle_for(run.font());
                if coords.iter().any(|&coord| coord.to_bits() != 0) {
                    let bits: smallvec::SmallVec<[i16; 4]> =
                        coords.iter().map(|coord| coord.to_bits()).collect();
                    font = self.font_instance(font, &bits);
                }
                let font_id = font.id();
                if Some(font_id) != primary {
                    self.diagnostics.fallback_runs += 1;
                }
                if !used_fonts.contains(&font_id) {
                    used_fonts.push(font_id);
                }
                self.diagnostics.shaping_runs += 1;

                positions.clear();
                positions.extend(parley_run.positioned_glyphs().map(|glyph| {
                    GlyphPosition {
                        id: glyph.id as u16,
                        // Incular's renderer uses `origin.y - offset.y`; Parley
                        // exposes glyph y from its top-left layout coordinate.
                        // Parley seeds positioned glyph x with the line
                        // alignment offset, so adding it again would translate
                        // aligned text twice.
                        offset: Offset::new(glyph.x, -glyph.y),
                        advance: glyph.advance,
                        cluster: starts
                            .next()
                            .expect("each positioned glyph has a visual cluster"),
                    }
                }));
                if runs.len() == 1 {
                    glyphs.extend(runs[0].glyphs.iter().copied());
                }
                if !runs.is_empty() {
                    glyphs.extend(positions.iter().copied());
                }
                runs.push(Arc::new(GlyphRun {
                    font,
                    font_size: run.font_size(),
                    origin: Offset::ZERO,
                    glyphs: Arc::from(positions.as_slice()),
                }));
                font_runs.push(FontRunDebug {
                    range: run.text_range(),
                    font: font_id,
                    direction: if run.is_rtl() { "rtl" } else { "ltr" },
                    caret_height: (run.font_metrics().ascent + run.font_metrics().descent).max(0.),
                    caret_ascent: run.font_metrics().ascent,
                });
            }
            debug_assert!(starts.next().is_none());
            // Every merged cluster, including zero-advance ones that only
            // carry caret stops; the layout derives its stops from these.
            clusters.merge_ligature_components();
            let cluster_spans: Arc<[TextClusterSpan]> = clusters
                .positions
                .iter()
                .map(|position| {
                    let source = position.range.start as u32..position.range.end as u32;
                    TextClusterSpan::new(source, position.left, position.right, position.rtl)
                })
                .collect();
            // The common one-run line has exactly the same positioned glyphs
            // for caret handling and painting. Share the immutable allocation
            // instead of retaining a second copy in TextLine.
            let glyphs = if runs.len() == 1 {
                runs[0].glyphs.clone()
            } else {
                glyphs.into()
            };
            lines.push(TextLine {
                // Clear the scratch list below: each run has one owner again
                // before the line boxes shift its glyphs in place.
                runs: runs.iter().cloned().collect(),
                glyphs,
                clusters: cluster_spans,
                width: metrics.advance,
                visible_advance: precise_end.map_or_else(
                    || (metrics.advance - metrics.hanging_advance).max(0.),
                    |_| precise_advance as f32,
                ),
                hanging_advance: metrics.hanging_advance,
                offset: metrics.offset,
                top: metrics.block_min_coord,
                baseline: metrics.baseline,
                ascent: metrics.baseline - metrics.block_min_coord,
                descent: metrics.block_max_coord - metrics.baseline,
                unscaled_ascent: metrics.baseline - metrics.content_block_min_coord,
                height: metrics.line_height,
                start: range.start,
                caret_end,
                end: range.end,
            });
            runs.clear();
            placeholders.extend(line_boxes);
        }

        if lines.is_empty() {
            lines.push(TextLine {
                runs: Arc::default(),
                glyphs: Arc::default(),
                clusters: Arc::default(),
                width: 0.0,
                visible_advance: 0.0,
                hanging_advance: 0.0,
                offset: 0.0,
                top: 0.0,
                baseline: 0.0,
                ascent: 0.0,
                descent: 0.0,
                unscaled_ascent: 0.0,
                height: 0.0,
                start: 0,
                caret_end: 0,
                end: 0,
            });
        }
        self.diagnostics.fallback_fonts_used += used_fonts.len().saturating_sub(1) as u64;
        let baseline = lines[0].baseline;
        let line_height = layout
            .lines()
            .next()
            .map_or(0.0, |line| line.metrics().line_height);
        let mut translated = TextLayout {
            lines: match lines.into_inner() {
                Ok(line) => Arc::from(line),
                Err(lines) => lines.into_vec().into(),
            },
            metrics: TextMetrics {
                size: Size::new(layout.width(), layout.height()),
                baseline,
                line_height,
            },
            font_runs: font_runs.iter().cloned().collect(),
            font_run_index: OnceLock::new(),
            retained_source_end: text.len(),
            natural_width: 0.,
            caret_positions: OnceLock::new(),
            line_carets: OnceLock::new(),
            overflowed: false,
            color_runs: Arc::default(),
            backgrounds: None,
            placeholders: if placeholders.is_empty() {
                // An empty Arc slice shares one static allocation.
                Arc::default()
            } else {
                placeholders.into()
            },
            discretionary_advances: None,
            strut: None,
            selection_run_heights: SelectionRunHeights::new(),
        };
        if has_join_controls(text) {
            // Carets keep Parley's complete grapheme boundaries. Selection
            // coverage separately excludes invisible format controls, even
            // when Parley attaches them to a visible grapheme.
            translated
                .caret_positions
                .get_or_init(|| translated.derive_caret_positions());
            for line in Arc::make_mut(&mut translated.lines) {
                let mut visible = Vec::with_capacity(line.clusters.len());
                for span in line.clusters.iter() {
                    let Some(component) = text.get(span.range()) else {
                        visible.push(*span);
                        continue;
                    };
                    let mut start = span.start;
                    for (offset, character) in component.char_indices() {
                        if matches!(character, '\u{200C}' | '\u{200D}') {
                            let end = span.start + offset as u32;
                            if start < end {
                                visible.push(span.with_source(start..end));
                            }
                            start = end + character.len_utf8() as u32;
                        }
                    }
                    if start < span.end() {
                        visible.push(span.with_source(start..span.end()));
                    }
                }
                line.clusters = visible.into();
            }
        }
        translated
    }
}

fn effective_word_spacing(style: &TextStyle) -> f32 {
    style
        .word_spacing
        .filter(|value| value.is_finite() && *value != 0.)
        .unwrap_or(0.)
}

fn shaping_language(style: &TextStyle) -> Option<parley::style::Language> {
    style
        .locale
        .as_deref()
        .and_then(|locale| locale.parse().ok())
}

/// The shaping properties of one style, applied to the whole paragraph or to
/// one styled byte range. A range leaves out those it shares with `base`, the
/// style of the whole paragraph: Parley resolves each property and splits its
/// style runs around it, and spans often differ in nothing but color.
fn for_each_style_property<'a>(
    style: &'a TextStyle,
    base: Option<&TextStyle>,
    mut push: impl FnMut(StyleProperty<'a, ()>),
) {
    let differs =
        |shared: fn(&TextStyle, &TextStyle) -> bool| base.is_none_or(|base| !shared(style, base));
    if differs(|a, b| a.family == b.family && a.fallback_families == b.fallback_families) {
        push(StyleProperty::FontFamily(TextEngine::font_stack(style)));
    }
    if differs(|a, b| a.size == b.size) {
        push(StyleProperty::FontSize(style.size.max(0.0)));
    }
    if differs(|a, b| a.weight == b.weight) {
        push(StyleProperty::FontWeight(ParleyFontWeight::new(
            style.weight.0 as f32,
        )));
    }
    if differs(|a, b| a.style == b.style) {
        push(StyleProperty::FontStyle(match style.style {
            FontStyle::Normal => parley::FontStyle::Normal,
            FontStyle::Italic => parley::FontStyle::Italic,
        }));
    }
    // Each run carries its effective locale, including None. Leaving a
    // missing value unset would inherit the first run's language because
    // the ranged builder uses that run for the paragraph defaults.
    if differs(|a, b| a.locale == b.locale) {
        push(StyleProperty::Locale(shaping_language(style)));
    }
    if differs(|a, b| a.letter_spacing == b.letter_spacing) {
        push(StyleProperty::LetterSpacing(style.letter_spacing));
    }
    if differs(|a, b| effective_word_spacing(a) == effective_word_spacing(b)) {
        push(StyleProperty::WordSpacing(effective_word_spacing(style)));
    }
    if let Some(settings) = &style.font_variations
        && differs(|a, b| a.font_variations == b.font_variations)
    {
        push(StyleProperty::FontVariations(
            parley::FontVariations::Source(Cow::Borrowed(settings)),
        ));
    }
    if let Some(settings) = &style.font_features
        && differs(|a, b| a.font_features == b.font_features)
    {
        push(StyleProperty::FontFeatures(parley::FontFeatures::Source(
            Cow::Borrowed(settings),
        )));
    }
    if let Some(line_height) = style.line_height
        && differs(|a, b| a.line_height == b.line_height && a.size == b.size)
        && let Some(parley_lh) = line_height.to_parley(style.size)
    {
        push(StyleProperty::LineHeight(parley_lh));
    }
}

/// The runs that precede `end` in the source, with the last one extended to
/// `new_len` bytes so an appended ellipsis keeps the style of the text before it.
fn clip_runs(runs: &[StyledTextRun], end: usize, new_len: usize) -> Vec<StyledTextRun> {
    let mut clipped: Vec<StyledTextRun> = runs
        .iter()
        .filter(|run| run.range.start < end)
        .map(|run| StyledTextRun {
            text: run.text.clone(),
            style: run.style.clone(),
            range: run.range.start..run.range.end.min(end),
        })
        .collect();
    if let Some(last) = clipped.last_mut() {
        last.range.end = new_len;
    }
    clipped
}

/// Per-range colors of a styled paragraph, or none when every run shares one
/// color (the paint color then covers the whole paragraph).
fn color_runs(runs: &[StyledTextRun]) -> Arc<[TextColorRun]> {
    if runs.windows(2).all(|pair| {
        pair[0].style.effective_foreground_color() == pair[1].style.effective_foreground_color()
            && pair[0].style.effective_foreground_blend()
                == pair[1].style.effective_foreground_blend()
    }) {
        return Arc::default();
    }
    runs.iter()
        .filter(|run| !run.range.is_empty())
        .map(|run| TextColorRun {
            range: run.range.clone(),
            color: run.style.effective_foreground_color(),
            blend: run.style.effective_foreground_blend(),
        })
        .collect::<Vec<_>>()
        .into()
}

// A highlighted line can have thousands of background ranges. Check
// the order of both edges once so each range only visits the clusters
// that can contribute to it. Never reorder clusters for selection.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ClusterOrder {
    Forward,
    Reverse,
    Visual,
    Unsorted,
}

impl ClusterOrder {
    pub(crate) fn of(clusters: &[TextClusterSpan]) -> Self {
        let before =
            |a: &TextClusterSpan, b: &TextClusterSpan| a.start <= b.start && a.end() <= b.end();
        if clusters.len() < 32 {
            Self::Unsorted
        } else if clusters.is_sorted_by(before) {
            Self::Forward
        } else if clusters.is_sorted_by(|a, b| before(b, a)) {
            Self::Reverse
        } else if clusters.is_sorted_by(|a, b| a.left <= b.left && a.right <= b.right) {
            Self::Visual
        } else {
            Self::Unsorted
        }
    }

    // In mixed-direction text the source bytes can jump around. The
    // resulting backgrounds are clipped to the glyph run, so clusters
    // wholly outside it cannot change the visible intervals.
    fn for_run(self, clusters: &[TextClusterSpan], left: f32, right: f32) -> &[TextClusterSpan] {
        if matches!(self, Self::Visual) && left < right {
            let first = clusters.partition_point(|c| c.right <= left);
            let rest = &clusters[first..];
            &rest[..rest.partition_point(|c| c.left < right)]
        } else {
            clusters
        }
    }

    fn overlapping(
        self,
        clusters: &[TextClusterSpan],
        start: usize,
        end: usize,
    ) -> &[TextClusterSpan] {
        match self {
            Self::Forward => {
                let first = clusters.partition_point(|c| c.end() as usize <= start);
                let rest = &clusters[first..];
                &rest[..rest.partition_point(|c| (c.start as usize) < end)]
            }
            Self::Reverse => {
                let first = clusters.partition_point(|c| c.start as usize >= end);
                let rest = &clusters[first..];
                &rest[..rest.partition_point(|c| c.end() as usize > start)]
            }
            Self::Visual | Self::Unsorted => clusters,
        }
    }
}

fn text_backgrounds(
    source: &Layout<()>,
    lines: &[TextLine],
    style: &TextStyle,
    spans: &[StyledTextRun],
    height_behavior: TextHeightBehavior,
) -> Option<Arc<[TextBackgroundRect]>> {
    let plain = spans.is_empty();
    if if plain {
        style.effective_background_color().is_none()
    } else {
        spans
            .iter()
            .all(|span| span.style.effective_background_color().is_none())
    } {
        return None;
    }

    let mut intervals = Vec::new();
    let mut backgrounds = Vec::new();
    for (line_index, (shaped, line)) in source.lines().zip(lines).enumerate() {
        if line.width <= 0. || line.runs.is_empty() {
            continue;
        }
        let order = if plain {
            ClusterOrder::Unsorted
        } else {
            ClusterOrder::of(&line.clusters)
        };
        for item in shaped.items() {
            let PositionedLayoutItem::GlyphRun(placed) = item else {
                continue;
            };
            let left = placed.offset().max(line.offset);
            let right = (placed.offset() + placed.advance()).min(line.offset + line.width);
            let run = placed.run();
            let font = run.font_metrics();
            let mut add = |x0: f32, x1: f32, style: &TextStyle, color_override: Option<Color>| {
                let x0 = x0.max(left);
                let x1 = x1.min(right);
                let leading = font.leading * 0.5;
                let mut ascent = font.ascent + leading;
                let mut descent = font.descent + leading;
                let desired = match style.line_height {
                    Some(crate::LineHeight::Multiplier(scale)) => scale * run.font_size(),
                    Some(crate::LineHeight::Absolute(height)) => height,
                    _ => 0.,
                };
                let natural = ascent + descent;
                if desired > f32::EPSILON && natural > 0. {
                    if style.leading_distribution == Some(TextLeadingDistribution::Even) {
                        let extra = (desired - natural) * 0.5;
                        ascent += extra;
                        descent += extra;
                    } else {
                        ascent *= desired / natural;
                        descent *= desired / natural;
                    }
                }
                if line_index == 0 && !height_behavior.apply_height_to_first_ascent {
                    ascent = font.ascent;
                }
                if line_index + 1 == lines.len() && !height_behavior.apply_height_to_last_descent {
                    descent = font.descent;
                }
                let y0 = line.baseline - ascent;
                let y1 = line.baseline + descent;
                if x0 < x1 && y0 < y1 {
                    backgrounds.push(TextBackgroundRect {
                        line: line_index,
                        rect: Rect::from_origin_size(
                            Offset::new(x0, y0),
                            Size::new(x1 - x0, y1 - y0),
                        ),
                        color_override,
                    });
                }
            };
            if plain {
                add(left, right, style, None);
            } else {
                let range = run.text_range();
                let visible = order.for_run(&line.clusters, left, right);
                let first = spans.partition_point(|span| span.range.end <= range.start);
                for span in spans[first..]
                    .iter()
                    .take_while(|span| span.range.start < range.end)
                {
                    let Some(paint) = span.style.effective_background_color() else {
                        continue;
                    };
                    let start = span.range.start.max(range.start);
                    let end = span.range.end.min(range.end);
                    let clusters = order.overlapping(visible, start, end);
                    line.collect_selection_spans(clusters, start..end, &mut intervals);
                    for &(x0, x1) in &intervals {
                        add(x0, x1, &span.style, Some(paint));
                    }
                }
            }
        }
    }
    (!backgrounds.is_empty()).then(|| backgrounds.into())
}

fn has_join_controls(text: &str) -> bool {
    text.contains('\u{200C}') || text.contains('\u{200D}')
}

/// Whether text laid out with `options` can be [`width_independent`].
fn may_be_width_independent(options: TextLayoutOptions) -> bool {
    matches!(
        options.align,
        TextAlign::Start | TextAlign::Left | TextAlign::Justify
    ) && options.text_direction != Some(TextDirection::Rtl)
}

/// Whether text laid out with `options` stays as it is while its lines break
/// at the same places: only its left edge is aligned.
fn may_keep_breaks(options: TextLayoutOptions) -> bool {
    options.wrap_width().is_some()
        && options.align != TextAlign::Justify
        && may_be_width_independent(options)
}

/// The widths at which Parley breaks `layout`, just wrapped, as it did.
///
/// Parley fills each line greedily: it goes back to the last break
/// opportunity when a cluster that isn't hanging whitespace ends past the
/// width. So the lines stay as they are from the width the longest one needs
/// up to the first at which one of them has room for the next line's first
/// word. The range is a little narrower than that, to stay clear of the
/// order in which Parley adds the advances up.
///
/// `None` with right-to-left text, whose place depends on the width.
fn same_breaks(layout: &Layout<()>, text: &str) -> Option<Range<f32>> {
    use parley::layout::BreakReason;

    if layout.is_rtl() {
        return None;
    }
    let (mut from, mut to) = (0_f32, f32::INFINITY);
    let mut lines = layout.lines().peekable();
    while let Some(line) = lines.next() {
        if line.runs().any(|run| run.is_rtl()) {
            return None;
        }
        let metrics = line.metrics();
        let slack = |width: f32| 1. / 64. + width * line.text_range().len() as f32 * f32::EPSILON;
        let needed = metrics.advance - metrics.hanging_advance;
        from = from.max(needed + slack(needed));
        let Some(next) = lines.peek() else {
            break;
        };
        let mut room = metrics.advance;
        // Parley doesn't tell where else it could have broken the text, so
        // this follows the next word while it plainly couldn't.
        let mut before = None;
        for cluster in next.runs().next()?.clusters() {
            let word = text.get(cluster.text_range())?;
            let first = word.chars().next()?;
            if before.is_some_and(|before| !joins_word(before, first)) {
                break;
            }
            room += cluster.advance();
            before = word.chars().next_back();
            // Broken inside a word, one more cluster would do.
            if line.break_reason() != BreakReason::Regular {
                break;
            }
        }
        if line.break_reason() != BreakReason::Explicit {
            to = to.min(room - slack(room));
        }
    }
    (from < to).then_some(from..to)
}

/// Whether a line never breaks between these characters. It answers for the
/// letters of alphabetic scripts, digits, and the punctuation that ends a
/// word (Unicode line breaking rules 13, 15d, 23 and 25 to 28), and says no
/// where it doesn't know.
fn joins_word(before: char, after: char) -> bool {
    let in_word = |c: char| {
        c.is_ascii_alphanumeric()
            || (matches!(c, '\u{c0}'..='\u{2af}' | '\u{370}'..='\u{52f}') && c.is_alphabetic())
    };
    in_word(before) && (in_word(after) || matches!(after, ',' | '.' | ':' | ';' | '!' | '?' | ')'))
}

/// Whether `layout` lays out identically at every width it fits: one
/// unclipped line, start-aligned in a left-to-right paragraph, unshifted.
fn width_independent(layout: &TextLayout, options: TextLayoutOptions) -> bool {
    may_be_width_independent(options)
        && !layout.overflowed
        && layout.lines.len() == 1
        && layout.lines[0].offset == 0.0
        && layout.font_runs.iter().all(|run| run.direction != "rtl")
}

fn clipped_layout(mut layout: TextLayout, limit: usize) -> TextLayout {
    let lines: Arc<[TextLine]> = layout.lines.iter().take(limit).cloned().collect();
    if let Some(carets) = layout.caret_positions.get_mut() {
        let retained = carets.partition_point(|position| position.line < lines.len());
        if retained < carets.len() {
            *carets = Arc::from(&carets[..retained]);
        }
    }
    let width = lines
        .iter()
        .fold(0.0_f32, |width, line| width.max(line.width));
    let height = lines.last().map_or(0., |line| line.top + line.height);
    layout.metrics.size = Size::new(width, height);
    layout.metrics.baseline = lines.first().map_or(0.0, |line| line.baseline);
    layout.retained_source_end = lines
        .last()
        .map_or(0, |line| line.end.min(layout.retained_source_end));
    if let Some(strut) = &mut layout.strut
        && strut.content.len() > lines.len()
    {
        strut.content = Box::from(&strut.content[..lines.len()]);
    }
    layout.lines = lines;
    layout.line_carets = OnceLock::new();
    layout.overflowed = true;
    if let Some(backgrounds) = &mut layout.backgrounds {
        let count = backgrounds.partition_point(|background| background.line < limit);
        if count < backgrounds.len() {
            *backgrounds = Arc::from(&backgrounds[..count]);
        }
    }
    if layout
        .placeholders
        .iter()
        .any(|placed| placed.line >= limit)
    {
        layout.placeholders = layout
            .placeholders
            .iter()
            .filter(|placed| placed.line < limit)
            .copied()
            .collect();
    }
    layout
}

/// Upper bound for an ellipsis candidate before reserving its mark:
/// accumulate the original shaped clusters in logical source order.
fn fitting_source_end(line: &TextLine, max_width: f32) -> usize {
    fn fit<'a>(
        span_order: impl IntoIterator<Item = &'a TextClusterSpan>,
        start: usize,
        max_width: f32,
    ) -> usize {
        let mut width = 0.;
        let mut end = start;
        for span in span_order {
            width += span.right - span.left;
            if width > max_width {
                break;
            }
            end = span.end() as usize;
        }
        end
    }
    if line
        .clusters
        .windows(2)
        .all(|pair| pair[0].start <= pair[1].start)
    {
        return fit(line.clusters.iter(), line.start, max_width);
    }
    let mut logical = line.clusters.iter().collect::<Vec<_>>();
    logical.compact_sort_by_key(|cluster| cluster.start);
    fit(logical, line.start, max_width)
}

/// The family as Parley reads it from [`push_family_name`]'s list entry, or
/// `None` for a name whose quote would end that entry early.
fn parley_family(family: &FontFamily) -> Option<parley::FontFamilyName<'_>> {
    use parley::{FontFamilyName, GenericFamily};
    Some(match family {
        FontFamily::SansSerif => FontFamilyName::Generic(GenericFamily::SansSerif),
        FontFamily::Serif => FontFamilyName::Generic(GenericFamily::Serif),
        FontFamily::Monospace => FontFamilyName::Generic(GenericFamily::Monospace),
        FontFamily::Cursive => FontFamilyName::Generic(GenericFamily::Cursive),
        FontFamily::SystemUi => FontFamilyName::Generic(GenericFamily::SystemUi),
        FontFamily::Named(name) if name.contains('\'') => return None,
        FontFamily::Named(name) => FontFamilyName::named(name),
    })
}

fn push_family_name(out: &mut String, family: &FontFamily) {
    if let FontFamily::Named(name) = family {
        out.push('\'');
        out.push_str(name);
        out.push('\'');
    } else {
        out.push_str(family.name());
    }
}

/// Identity for one font blob sighting. Pointer identity is stable because
/// `Blob` clones share the same backing allocation, so repeated sightings of
/// the same face never re-copy or re-hash the bytes.
type FontBlobKey = (usize, usize, u32);

fn font_blob_key(font: &parley::FontData) -> FontBlobKey {
    (
        font.data.as_ref().as_ptr() as usize,
        font.data.as_ref().len(),
        font.index,
    )
}

/// Bytes from each end of a font file that its [`FontId`] hashes.
const FONT_ID_SAMPLE_BYTES: usize = 64 * 1024;

/// The content identity of a font face, the same in every engine and for
/// every load of the same file, so renderers share one glyph cache per face.
///
/// A font file opens with its table directory, which records the length and
/// checksum of every table, so its length, its first and last bytes and the
/// face index tell files apart without reading all of a multi-megabyte CJK
/// font on each engine's first layout.
fn font_id(font: &parley::FontData) -> FontId {
    let bytes = font.data.as_ref();
    let mut hasher = FastHasher::default();
    if bytes.len() <= 2 * FONT_ID_SAMPLE_BYTES {
        bytes.hash(&mut hasher);
    } else {
        hasher.write_usize(bytes.len());
        hasher.write(&bytes[..FONT_ID_SAMPLE_BYTES]);
        hasher.write(&bytes[bytes.len() - FONT_ID_SAMPLE_BYTES..]);
    }
    hasher.write_u64(u64::from(font.index));
    FontId(hasher.finish())
}

/// Returns the shared handle for this font blob, building it (a sampled
/// content hash, no copy) on first sight only.
fn font_handle(engine: &mut TextEngine, font: &parley::FontData) -> FontHandle {
    let key = font_blob_key(font);
    if let Some(handle) = engine.font_handles.get(&key) {
        return handle.clone();
    }
    let id = font_id(font);
    // Share discovery's (typically memory-mapped) source instead of copying
    // the whole font file into a private heap allocation.
    let handle = FontHandle::with_face_index(
        id,
        FontBytes::from_shared(font.data.clone().into_raw_parts().0),
        font.index,
    );
    engine.font_handles.insert(key, handle.clone());
    handle
}

/// One line box in unrounded layout coordinates: its top and bottom edges
/// and its baseline.
#[derive(Clone, Copy, Debug)]
struct LineBox {
    top: f32,
    bottom: f32,
    baseline: f32,
}

/// Parley's unrounded line boxes, one per line.
fn line_boxes(layout: &Layout<()>) -> smallvec::SmallVec<[LineBox; 4]> {
    layout
        .lines()
        .map(|line| {
            let metrics = line.metrics();
            LineBox {
                top: metrics.block_min_coord,
                bottom: metrics.block_max_coord,
                baseline: metrics.baseline,
            }
        })
        .collect()
}

/// A line consisting entirely of bottom-aligned inline boxes gets its
/// height from those boxes, not from the font that shaped the synthetic
/// zero-width characters (there is no such glyph in Flutter's paragraph).
fn fit_bottom_aligned_placeholder_lines(
    layout: &Layout<()>,
    text: &str,
    placeholders: &[TextPlaceholder],
    boxes: &mut [LineBox],
) {
    for (line, bounds) in layout.lines().zip(boxes) {
        let Some(source_text) = text.get(line.text_range()) else {
            continue;
        };
        let source_text = source_text.trim_end_matches(['\r', '\n']);
        if source_text.is_empty() || !source_text.chars().all(|c| c == PLACEHOLDER_CHAR) {
            continue;
        }
        let mut top = f32::INFINITY;
        let mut bottom = f32::NEG_INFINITY;
        let mut count = 0;
        for item in line.items() {
            let PositionedLayoutItem::InlineBox(item) = item else {
                continue;
            };
            if !placeholders
                .get(item.id as usize)
                .is_some_and(|source| source.alignment == WidgetSpanAlignment::TextBottom)
            {
                break;
            }
            top = top.min(item.y);
            bottom = bottom.max(item.y + item.height);
            count += 1;
        }
        if count * PLACEHOLDER_CHAR.len_utf8() == source_text.len() {
            bounds.top = top;
            bounds.bottom = bottom;
            // Ignore the synthetic character's height adjustment without
            // moving the inline boxes relative to Parley's placement anchor.
            bounds.baseline = line.metrics().baseline;
        }
    }
}

/// Stacks the line boxes at whole-pixel heights while each baseline keeps
/// its unrounded distance from its line's top.
///
/// SkParagraph does this: a line's height is
/// `round(descent - ascent + leading)` of unrounded font metrics
/// (`InternalLineMetrics::height`), lines stack at those rounded heights,
/// and the baseline is the unrounded `leading / 2 - ascent`
/// (`InternalLineMetrics::baseline`). So 12 px Inter has a 15 px line with
/// its baseline at 11.625.
///
/// Glyphs paint on a whole-pixel baseline inside their line instead: the
/// line top plus the rounded ascent. Flutter's Windows raster draws 14 px
/// Inter at 2x on device row 2 * (top + 14), not on 2 * (top + 13.5625)
/// rounded (pixel scenes `text@1.25` and `text@2.0`), so only the reported
/// baseline keeps the fraction.
fn snap_line_boxes(translated: &mut TextLayout, boxes: &[LineBox]) {
    if boxes.len() != translated.lines.len() || boxes.is_empty() {
        return;
    }
    // (line top, reported baseline, glyph paint baseline) per line, computed on the
    // fly so a steady-state relayout allocates no per-line scratch.
    let shifts = || {
        boxes.iter().scan(0.0_f32, |top, line_box| {
            let ascent = line_box.baseline - line_box.top;
            let shift = (*top, *top + ascent, *top + ascent.round());
            *top += (line_box.bottom - line_box.top).max(0.).round();
            Some(shift)
        })
    };
    let top = boxes.iter().fold(0.0_f32, |top, line_box| {
        top + (line_box.bottom - line_box.top).max(0.).round()
    });
    if !translated.placeholders.is_empty() {
        let lines = &translated.lines;
        // Placeholders are pushed in ascending line order, so one cursor
        // over the shifts replaces a rescan from the first line per box.
        let mut shifts = shifts().enumerate().peekable();
        for placed in Arc::make_mut(&mut translated.placeholders) {
            while shifts.next_if(|(index, _)| *index < placed.line).is_some() {}
            if let (Some(line), Some(&(_, (_, baseline, _)))) = (
                lines.get(placed.line),
                shifts.peek().filter(|(index, _)| *index == placed.line),
            ) {
                // Flutter's placeholder bounds include the line's rounded
                // height minus its raw ascent and descent. Otherwise an odd
                // middle-aligned child can lie half a pixel above the
                // position reported by Paragraph.getBoxesForPlaceholders.
                let bounds = boxes[placed.line];
                let raw_height = (bounds.bottom - bounds.top).max(0.);
                let rounding_delta = raw_height.round() - raw_height;
                placed.rect.origin.y += baseline - line.baseline + rounding_delta;
            }
        }
    }
    for ((line, (line_top, baseline, paint_baseline)), bounds) in
        Arc::make_mut(&mut translated.lines)
            .iter_mut()
            .zip(shifts())
            .zip(boxes)
    {
        // Parley placed the glyphs on its own unrounded baseline.
        let shift = paint_baseline - line.baseline;
        line.top = line_top;
        line.baseline = baseline;
        line.ascent = bounds.baseline - bounds.top;
        line.descent = bounds.bottom - bounds.baseline;
        line.height = (bounds.bottom - bounds.top).max(0.).round();
        if shift == 0. {
            continue;
        }
        // Stored glyph y is negative layout space, as in `layout_document`.
        // The shift goes into the glyph offsets, not the run origin, and a
        // one-run line keeps sharing its glyphs with its paint run.
        let shift_glyphs = |glyphs: &mut Arc<[GlyphPosition]>| {
            // A freshly translated line owns its glyphs: shift them in place.
            for glyph in Arc::make_mut(glyphs) {
                glyph.offset.y -= shift;
            }
        };
        let shared = line.runs.len() == 1 && Arc::ptr_eq(&line.glyphs, &line.runs[0].glyphs);
        if shared {
            // Release the line's handle so the run's glyphs are unique.
            line.glyphs = Arc::default();
        }
        for run in Arc::make_mut(&mut line.runs) {
            shift_glyphs(&mut Arc::make_mut(run).glyphs);
        }
        if shared {
            line.glyphs = line.runs[0].glyphs.clone();
        } else {
            shift_glyphs(&mut line.glyphs);
        }
    }
    translated.metrics.size.height = top;
    translated.metrics.baseline = translated.lines[0].baseline;
    translated.metrics.line_height = translated.metrics.line_height.round();
}

/// Places an explicit line height's leading as Flutter's
/// `TextHeightBehavior` and `TextLeadingDistribution` do. Parley splits a
/// line's leading evenly above and below its content; `Proportional` splits
/// it in the ratio of the content's ascent to its descent instead. Without
/// `apply_height_to_first_ascent` the first line loses the leading above its
/// content, and without `apply_height_to_last_descent` the last line loses
/// the leading below it.
fn apply_height_behavior(
    boxes: &mut [LineBox],
    layout: &Layout<()>,
    behavior: TextHeightBehavior,
    style_distribution: Option<TextLeadingDistribution>,
) {
    let distribution = style_distribution.unwrap_or(behavior.leading_distribution);
    let count = boxes.len();
    for (index, (line_box, line)) in boxes.iter_mut().zip(layout.lines()).enumerate() {
        let metrics = line.metrics();
        let ascent = metrics.baseline - metrics.content_block_min_coord;
        let descent = metrics.content_block_max_coord - metrics.baseline;
        let height = metrics.block_max_coord - metrics.block_min_coord;
        if let TextLeadingDistribution::Proportional = distribution
            && ascent + descent > 0.
        {
            line_box.baseline = metrics.block_min_coord + height * ascent / (ascent + descent);
        }
        if index == 0 && !behavior.apply_height_to_first_ascent {
            line_box.top = line_box.baseline - ascent;
        }
        if index + 1 == count && !behavior.apply_height_to_last_descent {
            line_box.bottom = line_box.baseline + descent;
        }
    }
}
