//! Inline placeholder boxes (Flutter `PlaceholderSpan`) and paragraph struts
//! (Flutter `StrutStyle`).

use super::{
    LineBox, TextEngine, TextLayout, TextLayoutOptions, TextStyle, is_breakable_unicode_separator,
};
use crate::WidgetSpanAlignment;
use incular_core::{Rect, Size};
use parley::{AlignmentBaseline, BaselineShift, InlineBox, InlineBoxKind, Layout, VerticalAlign};
use std::sync::{Arc, OnceLock};

/// The object replacement character a placeholder occupies in plain text.
pub(super) const PLACEHOLDER_CHAR: char = '\u{fffc}';

/// The character shaped in a placeholder's place: zero-width and as long in
/// UTF-8 as U+FFFC, so every byte offset of the paragraph is unchanged and the
/// inline box alone supplies the placeholder's advance (SkParagraph shapes a
/// placeholder as its box, not as a glyph).
pub(super) const SHAPED_PLACEHOLDER_CHAR: char = '\u{200b}';

/// One inline box a paragraph reserves, as Flutter's `PlaceholderDimensions`
/// describe a `WidgetSpan`: its size, its vertical alignment and, for
/// baseline alignment, the distance from its top to its baseline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextPlaceholder {
    /// Caller identity, reported back on the placed box.
    pub id: u64,
    /// Byte index of the placeholder's U+FFFC in the paragraph text.
    pub index: usize,
    pub size: Size,
    pub alignment: WidgetSpanAlignment,
    /// Distance from the box top to its baseline for
    /// [`WidgetSpanAlignment::Baseline`]; `None` puts the bottom edge on the
    /// text baseline, as a child without a baseline does in Flutter.
    pub baseline: Option<f32>,
}

impl TextPlaceholder {
    #[must_use]
    pub const fn new(id: u64, index: usize, size: Size, alignment: WidgetSpanAlignment) -> Self {
        Self {
            id,
            index,
            size,
            alignment,
            baseline: None,
        }
    }

    #[must_use]
    pub const fn baseline(mut self, baseline: Option<f32>) -> Self {
        self.baseline = baseline;
        self
    }
}

/// Where a laid-out paragraph placed one [`TextPlaceholder`] (Flutter
/// `Paragraph.getBoxesForPlaceholders`), in paragraph coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextPlaceholderBox {
    pub id: u64,
    /// Byte index of the placeholder's U+FFFC in the paragraph text.
    pub index: usize,
    pub rect: Rect,
    /// Visual line holding the box.
    pub line: usize,
}

/// A paragraph strut resolved to line metrics (Flutter `StrutStyle`, applied
/// by SkParagraph's `TextLine` metrics): every line is at least this tall
/// above and below its baseline, or exactly this tall when `force` is set
/// (`forceStrutHeight`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStrut {
    /// Distance from the line top to the baseline.
    pub ascent: f32,
    /// Distance from the baseline to the line bottom.
    pub descent: f32,
    pub force: bool,
    /// Corrected font ascent and descent before distributing extra leading.
    pub(crate) box_ascent: f32,
    pub(crate) box_descent: f32,
    pub(crate) raw_ascent: f32,
}

impl TextStrut {
    /// Creates a strut with the supplied metrics and no extra leading.
    #[must_use]
    pub const fn from_metrics(ascent: f32, descent: f32, force: bool) -> Self {
        Self {
            ascent,
            descent,
            force,
            box_ascent: ascent,
            box_descent: descent,
            raw_ascent: ascent,
        }
    }

    pub(super) fn key(self) -> ([u32; 5], bool) {
        (
            [
                self.ascent.to_bits(),
                self.descent.to_bits(),
                self.box_ascent.to_bits(),
                self.box_descent.to_bits(),
                self.raw_ascent.to_bits(),
            ],
            self.force,
        )
    }
}

/// Applies a strut to unrounded line boxes: SkParagraph's
/// `InternalLineMetrics::updateLineMetrics` widens a line's ascent and
/// descent to the strut's, and `forceStrutHeight` replaces them.
pub(super) fn apply_strut(boxes: &mut [LineBox], strut: TextStrut) {
    for line_box in boxes {
        let (ascent, descent) = if strut.force {
            (strut.ascent, strut.descent)
        } else {
            (
                (line_box.baseline - line_box.top).max(strut.ascent),
                (line_box.bottom - line_box.baseline).max(strut.descent),
            )
        };
        line_box.top = line_box.baseline - ascent;
        line_box.bottom = line_box.baseline + descent;
    }
}

/// The placeholders that belong to `text`: those whose U+FFFC is still in it
/// (an ellipsized candidate keeps only a prefix), with their positions.
pub(super) fn placeholders_in<'a>(
    text: &'a str,
    placeholders: &'a [TextPlaceholder],
) -> impl Iterator<Item = (usize, &'a TextPlaceholder)> + 'a {
    placeholders
        .iter()
        .enumerate()
        .filter(move |(_, placeholder)| {
            text.get(placeholder.index..)
                .is_some_and(|rest| rest.starts_with(PLACEHOLDER_CHAR))
        })
}

/// `text` with each placeholder's U+FFFC replaced by the zero-width shaped
/// character.
pub(super) fn shaped_placeholder_text(text: &str, placeholders: &[TextPlaceholder]) -> String {
    let mut shaped = text.to_owned();
    let mut buffer = [0; 4];
    let replacement = SHAPED_PLACEHOLDER_CHAR.encode_utf8(&mut buffer);
    for (_, placeholder) in placeholders_in(text, placeholders) {
        let end = placeholder.index + PLACEHOLDER_CHAR.len_utf8();
        shaped.replace_range(placeholder.index..end, replacement);
    }
    shaped
}

/// The Parley box reserving `placeholder`. SkParagraph's
/// `Run::updateMetrics` places baseline, above- and below-baseline boxes by
/// the box alone, and top and bottom boxes against the enclosing font's
/// ascent and descent (Parley's text-top and text-bottom). A middle box is
/// centred on the font's ascent-descent midpoint, which needs the font
/// metrics; it starts at text-top and [`center_middle_boxes`] shifts it once
/// the paragraph is shaped.
pub(super) fn inline_box(placeholder: &TextPlaceholder) -> InlineBox {
    let height = placeholder.size.height.max(0.);
    let (baseline, vertical_align) = match placeholder.alignment {
        WidgetSpanAlignment::Baseline => (placeholder.baseline, VerticalAlign::BASELINE),
        WidgetSpanAlignment::AboveBaseline => (Some(height), VerticalAlign::BASELINE),
        WidgetSpanAlignment::BelowBaseline => (Some(0.), VerticalAlign::BASELINE),
        WidgetSpanAlignment::TextTop | WidgetSpanAlignment::Middle => {
            (None, VerticalAlign::TEXT_TOP)
        }
        WidgetSpanAlignment::TextBottom => (None, VerticalAlign::TEXT_BOTTOM),
    };
    InlineBox {
        id: placeholder.id,
        kind: InlineBoxKind::InFlow,
        index: placeholder.index,
        width: placeholder.size.width.max(0.),
        height,
        baseline,
        vertical_align,
    }
}

/// Centres middle-aligned boxes as SkParagraph's `kMiddle` does: the box
/// midpoint sits `(ascent - descent) / 2` above the baseline, with the
/// ascent and descent of the font shaping the placeholder's own character.
/// Returns whether any box moved, so the caller breaks the lines again.
pub(super) fn center_middle_boxes(
    layout: &mut Layout<()>,
    placeholders: &[TextPlaceholder],
) -> bool {
    let middles: Vec<(usize, f32)> = placeholders
        .iter()
        .filter(|placeholder| placeholder.alignment == WidgetSpanAlignment::Middle)
        .filter_map(|placeholder| {
            let (ascent, descent) = layout.lines().find_map(|line| {
                line.runs()
                    .find(|run| run.text_range().contains(&placeholder.index))
                    .map(|run| (run.font_metrics().ascent, run.font_metrics().descent))
            })?;
            let height = placeholder.size.height.max(0.);
            // Text-top puts the box top at the ascent; raise it so the
            // midpoint lands at (ascent - descent) / 2.
            let shift = height / 2. - (ascent + descent) / 2.;
            Some((placeholder.index, shift))
        })
        .collect();
    if middles.is_empty() {
        return false;
    }
    for inline_box in layout.inline_boxes_mut() {
        if let Some((_, shift)) = middles.iter().find(|(index, _)| *index == inline_box.index) {
            inline_box.vertical_align =
                VerticalAlign::new(AlignmentBaseline::TextTop, BaselineShift::Length(*shift));
        }
    }
    true
}

impl TextEngine {
    /// Measures temporary layout-only boxes at one text boundary, while
    /// every public text range in the result still indexes the input text.
    #[doc(hidden)]
    pub fn layout_with_transient_placeholders(
        &mut self,
        text: &str,
        style: &TextStyle,
        options: TextLayoutOptions,
        at: usize,
        sizes: &[Size],
    ) -> Arc<TextLayout> {
        if sizes.is_empty() || !text.is_char_boundary(at) {
            return self.layout_with_options(text, style, options);
        }
        let bytes = PLACEHOLDER_CHAR.len_utf8() * sizes.len();
        let mut display = String::with_capacity(text.len() + bytes);
        display.push_str(&text[..at]);
        display.extend(std::iter::repeat_n(PLACEHOLDER_CHAR, sizes.len()));
        display.push_str(&text[at..]);
        self.diagnostics.layouts_requested += 1;
        self.sync_application_fonts();
        self.tick_pools();
        debug_assert!(self.placeholders.is_empty());
        self.placeholders
            .extend(sizes.iter().enumerate().map(|(index, &size)| {
                TextPlaceholder::new(
                    index as u64,
                    at + index * PLACEHOLDER_CHAR.len_utf8(),
                    size,
                    WidgetSpanAlignment::TextBottom,
                )
            }));
        let mut layout = self.shape_and_wrap(&display, style, options, &[]);
        self.placeholders.clear();
        layout.collapse_transient_source_range(at, bytes);
        if sizes.len() > 1 && options.soft_wrap {
            layout.hang_whitespace_after_transient_line(text, at, options);
        }
        Arc::new(layout)
    }
}

impl TextLayout {
    // SkParagraph keeps breakable whitespace after an isolated inline
    // box on that line even if the box already fills the available width.
    // Parley lays that whitespace at the start of the next line instead.
    fn hang_whitespace_after_transient_line(
        &mut self,
        text: &str,
        at: usize,
        options: TextLayoutOptions,
    ) {
        use crate::TextAlign;
        let base_rtl = options.text_direction == Some(incular_config::TextDirection::Rtl);
        let space_end = at
            + text[at..]
                .chars()
                .take_while(|&c| c == ' ' || c == '\t' || is_breakable_unicode_separator(c))
                .map(char::len_utf8)
                .sum::<usize>();
        if space_end == at {
            return;
        }
        let Some(slot) = self
            .placeholders
            .iter()
            .filter(|slot| slot.rect.size.width > 0.)
            .max_by_key(|slot| slot.id)
            .copied()
        else {
            return;
        };
        let lines = Arc::make_mut(&mut self.lines);
        if slot.line + 1 >= lines.len() {
            return;
        }
        let (before, after) = lines.split_at_mut(slot.line + 1);
        let space_line = &mut before[slot.line];
        let following = &mut after[0];
        if !space_line.clusters.is_empty() || following.start != at || following.end <= space_end {
            return;
        }
        let is_space = |byte: u32| (byte as usize) < space_end;
        // Parley exposes clusters in visual order. A logically leading
        // RTL space is at the other end of that sequence.
        let mut spaces = following
            .clusters
            .iter()
            .filter(|cluster| is_space(cluster.start));
        let Some(first) = spaces.next() else {
            return;
        };
        let rtl = first.rtl;
        let (mut left, mut right, mut end) = (first.left, first.right, first.end as usize);
        for cluster in spaces {
            if cluster.rtl != rtl || cluster.end as usize > space_end {
                return;
            }
            left = left.min(cluster.left);
            right = right.max(cluster.right);
            end = end.max(cluster.end as usize);
        }
        let width = (right - left).max(0.);
        if end != space_end || width <= 0. {
            return;
        }
        // Stay at the logical trailing edge of the isolated box. Flutter
        // keeps an oversized RTL box inside the paragraph's leading
        // edge rather than letting the reserved caret margin shift it.
        let slot_left = slot.rect.origin.x.max(0.);
        let shift_into_blank_line = if rtl {
            slot_left - right
        } else {
            slot_left + slot.rect.size.width - left
        };
        let alignment_shift = match options.align {
            TextAlign::Center => width * 0.5,
            TextAlign::Right => width,
            TextAlign::Start | TextAlign::Justify if base_rtl => width,
            TextAlign::End if !base_rtl => width,
            _ => 0.,
        };
        let shift_following = alignment_shift - if rtl { 0. } else { width };
        let mut space_clusters = Vec::new();
        following.clusters = following
            .clusters
            .iter()
            .filter_map(|cluster| {
                let mut cluster = *cluster;
                if is_space(cluster.start) {
                    cluster.left += shift_into_blank_line;
                    cluster.right += shift_into_blank_line;
                    space_clusters.push(cluster);
                    None
                } else {
                    cluster.left += shift_following;
                    cluster.right += shift_following;
                    Some(cluster)
                }
            })
            .collect();
        space_line.clusters = space_clusters.into();
        let y_shift = following.baseline - space_line.baseline;
        let mut spaces = Vec::new();
        let mut suffix = Vec::new();
        for run in following.runs.iter() {
            let mut space_glyphs = Vec::new();
            let mut suffix_glyphs = Vec::new();
            for glyph in run.glyphs.iter() {
                let mut glyph = *glyph;
                if is_space(glyph.cluster) {
                    glyph.offset.x += shift_into_blank_line;
                    glyph.offset.y += y_shift;
                    space_glyphs.push(glyph);
                } else {
                    glyph.offset.x += shift_following;
                    suffix_glyphs.push(glyph);
                }
            }
            for (runs, glyphs) in [(&mut spaces, space_glyphs), (&mut suffix, suffix_glyphs)] {
                if !glyphs.is_empty() {
                    runs.push(Arc::new(incular_rendering::GlyphRun {
                        glyphs: glyphs.into(),
                        ..(**run).clone()
                    }));
                }
            }
        }
        for (line, runs) in [(space_line, spaces), (following, suffix)] {
            line.glyphs = runs
                .iter()
                .flat_map(|run| run.glyphs.iter().copied())
                .collect();
            line.runs = runs.into();
        }
        let (before, after) = lines.split_at_mut(slot.line + 1);
        let space_line = &mut before[slot.line];
        let following = &mut after[0];
        space_line.caret_end = space_end;
        space_line.end = space_end;
        space_line.offset = if rtl { slot_left - width } else { slot_left };
        if slot_left != slot.rect.origin.x {
            let slots = Arc::make_mut(&mut self.placeholders);
            if let Some(placed) = slots.iter_mut().find(|placed| placed.id == slot.id) {
                placed.rect.origin.x = slot_left;
            }
        }
        space_line.hanging_advance += width;
        space_line.width += width;
        following.start = space_end;
        following.offset += alignment_shift;
        following.width = (following.width - width).max(0.);
        following.visible_advance = (following.visible_advance - width).max(0.);
    }

    fn collapse_transient_source_range(&mut self, start: usize, bytes: usize) {
        let map = |index: usize| {
            if index <= start {
                index
            } else {
                index.saturating_sub(bytes).max(start)
            }
        };
        self.retained_source_end = map(self.retained_source_end);
        self.font_run_index = OnceLock::new();
        self.caret_positions = OnceLock::new();
        self.line_carets = OnceLock::new();
        for line in Arc::make_mut(&mut self.lines) {
            line.start = map(line.start);
            line.caret_end = map(line.caret_end);
            line.end = map(line.end);
            for position in Arc::make_mut(&mut line.glyphs) {
                position.cluster = map(position.cluster as usize) as u32;
            }
            for run in Arc::make_mut(&mut line.runs) {
                for position in Arc::make_mut(&mut Arc::make_mut(run).glyphs) {
                    position.cluster = map(position.cluster as usize) as u32;
                }
            }
            line.clusters = line
                .clusters
                .iter()
                .filter_map(|cluster| {
                    let begin = map(cluster.start as usize) as u32;
                    let end = map(cluster.end as usize) as u32;
                    (end > begin).then_some(crate::TextClusterSpan {
                        start: begin,
                        end,
                        ..*cluster
                    })
                })
                .collect();
        }
        for run in Arc::make_mut(&mut self.font_runs) {
            run.range = map(run.range.start)..map(run.range.end);
        }
        for run in Arc::make_mut(&mut self.color_runs) {
            run.range = map(run.range.start)..map(run.range.end);
        }
        if let Some(heights) = &mut self.selection_run_heights {
            for height in Arc::make_mut(heights) {
                height.range = map(height.range.start)..map(height.range.end);
            }
        }
        for placeholder in Arc::make_mut(&mut self.placeholders) {
            placeholder.index = map(placeholder.index);
        }
    }
}
