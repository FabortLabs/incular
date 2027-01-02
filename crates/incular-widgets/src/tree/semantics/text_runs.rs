//! Where the text of editors and selectable text is, for screen readers that
//! read it by character, word and line.
//!
//! Nothing here runs unless a reader asks, and the runs of a text are built
//! only when its layout or the text has changed.

use super::*;
use crate::render_object::FieldLayout;
use incular_semantics::{
    MAX_TEXT_RUN_CHARACTERS, SemanticCharacter, SemanticText, SemanticTextLine, SemanticTextLines,
    SemanticTextRun, SemanticTextSource,
};
use incular_text::{TextClusterSpan, TextGeometry, TextLineRef};
use std::{
    any::Any,
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};

impl SemanticTextSource for WidgetTree {
    fn visit_semantic_texts(&self, visit: &mut dyn FnMut(SemanticText<'_>)) {
        for &element in &self.tracked.text_fields {
            self.visit_field_text(element, visit);
        }
        for &element in &self.tracked.selectable_texts {
            self.visit_selectable_text(element, visit);
        }
    }
}

impl WidgetTree {
    fn visit_field_text(
        &self,
        element: ElementId,
        visit: &mut dyn FnMut(SemanticText<'_>),
    ) -> Option<()> {
        let node = self.semantic_node_for_element(element)?;
        let render = self.render_id(element)?;
        let entry = self.renders.get(render.0)?;
        let RenderKind::TextField(field) = entry.object.kind() else {
            return None;
        };
        if field.obscure_text {
            return None;
        }
        let layout = entry.field_layout()?;
        let state = self.text_field_state_live(render);
        let scroll = field.scroll_offset(state.scroll_x, state.scroll_y);
        let top = crate::tree::text::text_field_content_top(
            field,
            entry.size.height,
            layout.metrics().line_height,
            field.content_padding,
        );
        let origin = Offset::new(field.content_padding.left - scroll.x, top - scroll.y);
        // Text that is being composed is in the layout but not in the value.
        let shows = |text: &str| {
            field.controller.preedit().is_none()
                && field.controller.with_value(|value| value.text == text)
        };
        let direction = field.text_direction;
        visit(SemanticText {
            node,
            layout: match &layout {
                FieldLayout::Whole(layout, _) => layout.clone() as Arc<dyn Any>,
                FieldLayout::Paragraphs(layout) => layout.clone(),
            },
            transform: incular_core::Transform::translation(origin)
                .then(self.render_world_transform(render)),
            selection: None,
            lines: &LaidOutText {
                layout: &layout,
                keeps_lines: matches!(layout, FieldLayout::Paragraphs(_)),
                direction,
                shows: &shows,
            },
        });
        Some(())
    }

    fn visit_selectable_text(
        &self,
        element: ElementId,
        visit: &mut dyn FnMut(SemanticText<'_>),
    ) -> Option<()> {
        let node = self.semantic_node_for_element(element)?;
        let render = self.render_id(element)?;
        let layout = self.renders.get(render.0)?.text_layout()?;
        let WidgetKind::SelectableText { text: shown, .. } =
            self.elements.get(element.0)?.widget.kind()
        else {
            return None;
        };
        let direction = self
            .ambient_text_direction(Some(element))
            .unwrap_or_default();
        visit(SemanticText {
            node,
            layout: layout.clone(),
            transform: self.render_world_transform(render),
            selection: self
                .retained_paragraph_selections(element)
                .pop()
                .map(|selection| incular_semantics::TextSelection {
                    base: selection.base,
                    extent: selection.extent,
                }),
            lines: &LaidOutText {
                layout,
                keeps_lines: false,
                direction,
                shows: &|text| text == shown,
            },
        });
        Some(())
    }
}

struct LaidOutText<'a, L> {
    layout: &'a L,
    /// Whether an edit leaves the lines of other paragraphs where they are in
    /// memory, as a [`TextDocumentLayout`](incular_text::TextDocumentLayout)
    /// does, and not only looking the same.
    keeps_lines: bool,
    /// Of the lines that show no direction themselves.
    direction: TextDirection,
    /// Whether the layout is of a text, and not of what an input method or a
    /// spoken value puts in its place.
    shows: &'a dyn Fn(&str) -> bool,
}

impl<L: TextGeometry> LaidOutText<'_, L> {
    fn lays_out(&self, text: &str) -> bool {
        (self.shows)(text)
            && self
                .layout
                .line_count()
                .checked_sub(1)
                .and_then(|last| self.layout.get_line(last))
                .is_some_and(|last| last.caret_end() == text.len())
    }

    /// A hash of what the runs of a line are made of.
    fn identity(&self, line: &TextLineRef<'_>, text: Option<&str>) -> u64 {
        let mut hasher = DefaultHasher::new();
        if self.keeps_lines {
            std::ptr::from_ref(line.shaped()).hash(&mut hasher);
            text.map(str::len).hash(&mut hasher);
            return hasher.finish();
        }
        text.hash(&mut hasher);
        line.offset().to_bits().hash(&mut hasher);
        line.height().to_bits().hash(&mut hasher);
        for cluster in line.clusters() {
            let range = cluster.range();
            (range.start - line.start()).hash(&mut hasher);
            (range.end - line.start()).hash(&mut hasher);
            cluster.is_rtl().hash(&mut hasher);
            cluster.left.to_bits().hash(&mut hasher);
            cluster.right.to_bits().hash(&mut hasher);
        }
        hasher.finish()
    }
}

impl<L: TextGeometry> SemanticTextLines for LaidOutText<'_, L> {
    fn lines(&self, text: &str) -> Vec<SemanticTextLine> {
        if self.lays_out(text) {
            let mut lines = self.layout.lines().peekable();
            std::iter::from_fn(|| {
                let line = lines.next()?;
                // A hard line end is between two lines and belongs to the first.
                let end = lines.peek().map_or(text.len(), TextLineRef::start);
                Some(SemanticTextLine {
                    identity: Some(self.identity(&line, text.get(line.start()..end))),
                    start: line.start(),
                    top: line.top(),
                })
            })
            .collect()
        } else {
            paragraphs(text)
                .map(|(start, _)| SemanticTextLine {
                    identity: None,
                    start,
                    top: 0.,
                })
                .collect()
        }
    }

    fn runs(&self, text: &str, lines: Range<usize>) -> Vec<SemanticTextRun> {
        if !self.lays_out(text) {
            return paragraph_runs(text, lines, self.layout.metrics().size, self.direction);
        }
        let start_of = |line| {
            self.layout
                .get_line(line)
                .map_or(text.len(), |line| line.start())
        };
        let mut builder = RunBuilder::new(
            text,
            start_of(lines.start)..start_of(lines.end),
            lines.len(),
        );
        for line in lines {
            if let Some(laid_out) = self.layout.get_line(line) {
                // A hard line end is between two lines and belongs to the first.
                let end = start_of(line + 1);
                builder.line(&laid_out, end, self.direction);
            }
        }
        builder.runs
    }
}

/// Where each paragraph of `text` starts, and the paragraph with its end.
fn paragraphs(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut start = 0;
    let last = (text.is_empty() || text.ends_with('\n')).then_some("");
    text.split_inclusive('\n')
        .chain(last)
        .map(move |paragraph| {
            let at = start;
            start += paragraph.len();
            (at, paragraph)
        })
}

/// The runs of some paragraphs of `text` where its lines aren't known. The
/// characters have no place of their own.
fn paragraph_runs(
    text: &str,
    range: Range<usize>,
    size: Size,
    direction: TextDirection,
) -> Vec<SemanticTextRun> {
    let mut builder = RunBuilder::new(text, 0..text.len(), range.len());
    let bounds = Rect::from_origin_size(Offset::ZERO, size);
    for (start, paragraph) in paragraphs(text).skip(range.start).take(range.len()) {
        builder.start(start, bounds, direction, true);
        for end in incular_text::grapheme_ends(paragraph) {
            builder.character(start + end, (0., 0.));
        }
    }
    builder.runs
}

struct RunBuilder<'a> {
    text: &'a str,
    runs: Vec<SemanticTextRun>,
    words: std::iter::Peekable<std::vec::IntoIter<usize>>,
    // Kept from line to line for their allocations.
    clusters: Vec<TextClusterSpan>,
    shared: Vec<usize>,
}

impl<'a> RunBuilder<'a> {
    /// Builds runs of `part` of the text, which has to begin and end between
    /// two words.
    fn new(text: &'a str, part: Range<usize>, lines: usize) -> Self {
        let mut words = incular_text::accessibility_word_starts(&text[part.clone()]);
        for word in &mut words {
            *word += part.start;
        }
        Self {
            text,
            runs: Vec::with_capacity(lines),
            words: words.into_iter().peekable(),
            clusters: Vec::new(),
            shared: Vec::new(),
        }
    }

    fn start(&mut self, at: usize, bounds: Rect, direction: TextDirection, starts_line: bool) {
        self.runs.push(SemanticTextRun {
            range: at..at,
            bounds,
            direction,
            starts_line,
            characters: Vec::new(),
            word_starts: Vec::new(),
        });
    }

    /// Adds the character that ends at `end` to the current run. Its edges,
    /// left and right, are the layout's until the run is placed.
    fn character(&mut self, end: usize, (mut left, mut right): (f32, f32)) {
        loop {
            let run = self.runs.last().expect("a run has been started");
            let from = run.range.end;
            if run.characters.len() == MAX_TEXT_RUN_CHARACTERS {
                let (bounds, direction) = (run.bounds, run.direction);
                self.start(from, bounds, direction, false);
            }
            // Marks piled on a letter can take more bytes than a length holds.
            let to = self
                .text
                .floor_char_boundary(end.min(from + usize::from(u8::MAX)));
            let run = self.runs.last_mut().expect("a run has been started");
            while let Some(word) = self.words.next_if(|&word| word < to) {
                if word >= from {
                    run.word_starts.push(run.characters.len() as u8);
                }
            }
            run.characters.push(SemanticCharacter {
                length: (to - from) as u8,
                position: left,
                width: right - left,
            });
            run.range.end = to;
            if to == end {
                return;
            }
            // The rest of it has no width of its own.
            if run.direction == TextDirection::Rtl {
                right = left;
            } else {
                left = right;
            }
        }
    }

    /// Adds the runs of a line whose text goes up to `end`.
    fn line(&mut self, line: &TextLineRef<'_>, end: usize, direction: TextDirection) {
        let text = self.text.get(line.start()..end).unwrap_or_default();
        let mut clusters = std::mem::take(&mut self.clusters);
        clusters.clear();
        clusters.extend(line.clusters());
        if !clusters.is_sorted_by_key(|cluster| cluster.start) {
            clusters.sort_by_key(|cluster| cluster.start);
        }
        let first = self.runs.len();
        let bounds = Rect::from_origin_size(
            Offset::new(line.offset(), line.top()),
            Size::new(0., line.height()),
        );
        let mut start = line.start();
        let mut next = 0;
        // The characters that share a cluster, as those of a ligature do.
        let mut shared = std::mem::take(&mut self.shared);
        let mut ends = incular_text::grapheme_ends(text)
            .map(|end| line.start() + end)
            .peekable();
        while let Some(end) = ends.next() {
            shared.clear();
            shared.push(end);
            while let Some(cluster) = clusters.get(next)
                && cluster.end() as usize <= start
            {
                next += 1;
            }
            let drawn = clusters[next..]
                .iter()
                .take_while(|cluster| (cluster.start as usize) < end)
                .map(|cluster| (cluster.left, cluster.right, cluster.is_rtl()))
                .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1), a.2));
            if drawn.is_some() {
                let cluster_end = clusters[next].end() as usize;
                shared.extend(std::iter::from_fn(|| {
                    ends.next_if(|&end| end <= cluster_end)
                }));
            }
            let current = self.runs[first..].last();
            let direction = match (drawn, current) {
                (Some((.., true)), _) => TextDirection::Rtl,
                (Some((.., false)), _) => TextDirection::Ltr,
                (None, Some(run)) => run.direction,
                (None, None) => direction,
            };
            // A line end or a control character shows nothing. It is where the
            // run ends.
            let (left, right) = drawn.map_or_else(
                || {
                    let edge = current.and_then(|run| run.characters.last()).map_or(
                        bounds.origin.x,
                        |last| match direction {
                            TextDirection::Rtl => last.position,
                            TextDirection::Ltr => last.position + last.width,
                        },
                    );
                    (edge, edge)
                },
                |(left, right, _)| (left, right),
            );
            if current.is_none_or(|run| run.direction != direction) {
                let starts_line = current.is_none();
                self.start(start, bounds, direction, starts_line);
            }
            let width = (right - left) / shared.len() as f32;
            for (index, &end) in shared.iter().enumerate() {
                let index = match direction {
                    TextDirection::Rtl => shared.len() - 1 - index,
                    TextDirection::Ltr => index,
                };
                let left = left + width * index as f32;
                self.character(end, (left, left + width));
                start = end;
            }
        }
        if self.runs.len() == first {
            // An empty line still has a place for the caret.
            self.start(line.start(), bounds, direction, true);
        }
        for run in &mut self.runs[first..] {
            place(run);
        }
        self.clusters = clusters;
        self.shared = shared;
    }
}

/// Fits the bounds of a run to its characters, and counts their edges from
/// the side where the run begins.
fn place(run: &mut SemanticTextRun) {
    let Some(left) = run.characters.iter().map(|c| c.position).reduce(f32::min) else {
        return;
    };
    let right = run
        .characters
        .iter()
        .map(|c| c.position + c.width)
        .fold(left, f32::max);
    run.bounds.origin.x = left;
    run.bounds.size.width = right - left;
    for character in &mut run.characters {
        character.position = if run.direction == TextDirection::Rtl {
            right - (character.position + character.width)
        } else {
            character.position - left
        };
    }
}
