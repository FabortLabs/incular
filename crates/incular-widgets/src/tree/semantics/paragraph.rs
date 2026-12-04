//! Independent semantic children of one retained rich-text render box.

use super::*;
use incular_semantics::SemanticTextAttributes;
use incular_text::{
    InlineSpan, TextLayout, TextSpan, TextSpanGesture, TextSpanGestureKind,
    combine_inline_span_semantics,
};

#[derive(Clone, Debug, PartialEq)]
pub(in crate::tree) enum ParagraphSemanticPart {
    Text {
        bytes: std::ops::Range<usize>,
        label: String,
        identifier: Option<String>,
        attributes: Option<Arc<SemanticTextAttributes>>,
        gesture: Option<TextSpanGesture>,
    },
    Placeholder(usize),
}

impl ParagraphSemanticPart {
    pub(in crate::tree) fn for_spans(
        span: &TextSpan,
        has_placeholders: bool,
    ) -> Option<(Arc<[Self]>, bool)> {
        fn needs_own_semantics(span: &TextSpan) -> bool {
            span.semantics_identifier.is_some()
                || span.gesture.is_some()
                || span.children.iter().any(
                    |child| matches!(child, InlineSpan::Text(span) if needs_own_semantics(span)),
                )
        }
        let merge_inline = !needs_own_semantics(span);
        if merge_inline && !has_placeholders {
            return None;
        }
        let spans = span.semantics_information();
        let parts = {
            let mut offset = 0;
            let mut placeholder_index = 0;
            combine_inline_span_semantics(&spans)
                .into_iter()
                .filter_map(|span| {
                    let start = offset;
                    offset += span.text.len();
                    if span.is_placeholder {
                        let slot = placeholder_index;
                        placeholder_index += 1;
                        return Some(Self::Placeholder(slot));
                    }
                    if start == offset {
                        return None;
                    }
                    let attributes: Vec<_> = span
                        .string_attributes
                        .into_iter()
                        .map(super::super::descriptors::paragraph_string_attribute)
                        .collect();
                    Some(Self::Text {
                        bytes: start..offset,
                        label: span.label,
                        identifier: span.identifier.map(str::to_owned),
                        gesture: span.gesture.cloned(),
                        attributes: (!attributes.is_empty()).then(|| {
                            Arc::new(SemanticTextAttributes {
                                label: attributes,
                                ..Default::default()
                            })
                        }),
                    })
                })
                .collect()
        };
        Some((parts, merge_inline))
    }
}

/// Semantics derived from committed editable spans, not from their paint
/// runs. Only opt-in rich editors allocate these fragment tables.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::tree) struct EditableSpanSemantics {
    pub(in crate::tree) fragments: Option<Arc<[ParagraphSemanticPart]>>,
    pub(in crate::tree) spoken: Option<incular_semantics::AttributedString>,
}

impl EditableSpanSemantics {
    pub(in crate::tree) fn new(root: &TextSpan, plain: &str) -> Self {
        let spans = root.semantics_information();
        let fragments = spans
            .iter()
            .any(|span| span.gesture.is_some())
            .then(|| ParagraphSemanticPart::for_spans(root, false).map(|(parts, _)| parts))
            .flatten();
        let mut spoken = None;
        if spans
            .iter()
            .any(|span| span.semantics_label.is_some() || span.spell_out || span.locale.is_some())
        {
            let mut text = String::with_capacity(plain.len());
            let mut attributes = Vec::new();
            let mut offset = 0;
            for span in spans {
                let label = span.semantics_label.unwrap_or(span.text);
                attributes.extend(span.string_attributes().map(|attribute| {
                    let attribute =
                        super::super::descriptors::paragraph_string_attribute(attribute);
                    let range = attribute.range();
                    attribute.with_range((range.start + offset)..(range.end + offset))
                }));
                text.push_str(label);
                offset += label.encode_utf16().count();
            }
            spoken =
                incular_semantics::AttributedString::try_with_attributes(text, attributes).ok();
        }
        Self { fragments, spoken }
    }
}

impl WidgetTree {
    pub(super) fn editable_span_semantics(
        &self,
        render: RenderObjectId,
    ) -> Option<&EditableSpanSemantics> {
        let node = self.renders.get(render.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let spans = field.literal_spans.as_ref()?;
        (!field.obscure_text && spans.is_current(&field.controller)).then_some(&spans.semantics)
    }

    pub(super) fn editable_has_semantic_fragments(&self, render: RenderObjectId) -> bool {
        let Some(node) = self.renders.get(render.0) else {
            return false;
        };
        self.editable_target_platform != incular_config::TargetPlatform::MacOs
            && matches!(node.object.kind(), RenderKind::TextField(field) if field.read_only)
            && self
                .editable_span_semantics(render)
                .is_some_and(|spans| spans.fragments.is_some())
    }

    /// A semantic activation on one span uses that same recognizer's
    /// callback, not the containing paragraph's activation or focus.
    #[doc(hidden)]
    pub fn semantic_paragraph_gesture(
        &self,
        node: SemanticNodeId,
        action: SemanticActionKind,
    ) -> Option<TextSpanGesture> {
        let (owner, gesture) = self.paragraph_semantic_targets.get(&node)?;
        (self.semantics.node(node)?.actions.contains(&action)
            && !self.pointer_actions_blocked(*owner))
        .then(|| gesture.clone())
        .flatten()
    }

    /// Reveals an independently announced fragment, rather than the
    /// entire paragraph (which may already extend through the viewport).
    #[doc(hidden)]
    pub fn semantic_show_paragraph_fragment_on_screen(&self, node: SemanticNodeId) -> bool {
        let Some(((owner, _), fragment)) = self
            .paragraph_semantic_targets
            .get(&node)
            .zip(self.semantics.node(node))
        else {
            return false;
        };
        fragment.state.implicit_show_on_screen
            && self.reveal_semantic_bounds(*owner, fragment.bounds)
    }

    fn paragraph_ancestor_paint_clip(&self, paragraph: ElementId) -> Option<Rect> {
        let mut ancestor = self.parent(paragraph);
        let mut visible: Option<Rect> = None;
        while let Some(owner) = ancestor {
            let entry = self.elements.get(owner.0)?;
            let render = self.renders.get(entry.render.0)?;
            let kind = render.object.kind();
            let clip = match kind {
                RenderKind::Scroll { clip_behavior, .. } if *clip_behavior != Clip::None => {
                    Some(Rect::from_origin_size(Offset::ZERO, render.size))
                }
                RenderKind::SliverViewport { config } if config.clip_behavior != Clip::None => {
                    Some(Rect::from_origin_size(Offset::ZERO, render.size))
                }
                _ => render
                    .object
                    .layers
                    .approximate_box_paint_clip(kind, render.size),
            };
            if let Some(clip) = clip {
                let world = self.render_world_transform(entry.render);
                let bounds = world.transform_rect_bbox(clip);
                visible = Some(visible.map_or(bounds, |outer| {
                    outer.intersection(bounds).unwrap_or_default()
                }));
            }
            ancestor = entry.parent;
        }
        visible
    }

    fn take_paragraph_semantic_parts(&mut self, paragraph: ElementId) -> Vec<SemanticNodeId> {
        let parts = self
            .paragraph_semantic_nodes
            .remove(&paragraph)
            .unwrap_or_default();
        for id in &parts {
            self.paragraph_semantic_targets.remove(id);
        }
        parts
    }
    /// RenderParagraph's child-configuration delegate: interleave compatible
    /// inline labels with the paragraph's own spoken fragments. Keep each
    /// paragraph's placeholder slots local, including nested paragraphs.
    pub(super) fn push_ordered_inline_paragraph_labels(
        &self,
        element: ElementId,
        merged: &mut MergedSemanticSummary,
        push_inline: fn(&WidgetTree, ElementId, &mut MergedSemanticSummary),
    ) {
        let entry = self.element_live(element, "semantic inline paragraph remains mounted");
        let Some(parts) = &entry.widget.semantic_properties().paragraph_parts else {
            return;
        };
        let render = self.render_live(
            entry.render,
            "semantic inline paragraph render remains live",
        );
        let RenderKind::Text {
            text_direction,
            inline,
            ..
        } = render.object.kind()
        else {
            return;
        };
        let direction = Some(*text_direction);
        let mut placed_children = FastHashMap::default();
        if let Some((inline, layout)) = inline.as_ref().zip(render.text_layout()) {
            let placed: FastHashSet<_> =
                layout.placeholders.iter().map(|item| item.index).collect();
            for (&slot, &child) in inline.slots.iter().zip(&entry.children) {
                if placed.contains(&inline.placeholders[slot].index) {
                    // An empty inline semantics annotation can still supply
                    // speech in the merged-label path. A truncated placeholder
                    // has no placement and does not contribute.
                    placed_children.insert(slot, child);
                }
            }
        }
        for part in parts.iter() {
            match part {
                ParagraphSemanticPart::Text {
                    label, attributes, ..
                } => {
                    merged.add_label(
                        label,
                        direction,
                        attributes
                            .as_ref()
                            .map_or(&[], |attributes| attributes.label.as_slice()),
                    );
                }
                ParagraphSemanticPart::Placeholder(slot) => {
                    if let Some(&child) = placed_children.get(slot) {
                        push_inline(self, child, merged);
                    }
                }
            }
        }
    }

    /// Assembles text fragments without adding render boxes or changing layout.
    /// Existing nodes are reused in reading order; losing a trailing fragment
    /// drops its ID instead of retaining it for a later, unrelated fragment.
    pub(super) fn assemble_paragraph_semantics(
        &mut self,
        paragraph: ElementId,
        parent: SemanticNodeId,
        edges: &[(u32, u32, ElementId)],
        child_ids: &mut Vec<SemanticNodeId>,
        changes: &mut SyntheticSemanticChanges,
    ) {
        let entry = self.element_live(paragraph, "semantic paragraph remains live");
        let properties = entry.widget.semantic_properties();
        let render = self.render_live(entry.render, "semantic paragraph render remains live");
        let kind = render.object.shared_kind();
        let parts = match kind.as_ref() {
            RenderKind::Text {
                text,
                text_direction,
                inline,
                ..
            } => properties
                .paragraph_parts
                .as_ref()
                .filter(|_| !properties.merge_inline_paragraph)
                .map(|parts| {
                    (
                        parts.clone(),
                        text.as_ref(),
                        *text_direction,
                        inline.as_deref(),
                    )
                }),
            RenderKind::TextField(field) if self.editable_has_semantic_fragments(entry.render) => {
                field.literal_spans.as_ref().and_then(|spans| {
                    Some((
                        spans.semantics.fragments.as_ref()?.clone(),
                        spans.plain.as_str(),
                        field.text_direction,
                        field.inline.as_ref(),
                    ))
                })
            }
            _ => None,
        };
        let Some((parts, text, direction, inline)) = parts else {
            // Old IDs are disposed by the detached-child sweep.
            let _ = self.take_paragraph_semantic_parts(paragraph);
            return;
        };
        let editable = matches!(kind.as_ref(), RenderKind::TextField(_));
        let Some(layout) = render.text_layout().cloned() else {
            return;
        };
        let constraints = render.constraints.unwrap_or_default();
        let world = self.render_world_transform(entry.render);
        // Inline children may contribute zero, one, or several independent
        // semantics nodes. Allocate the slot map only for a paragraph that
        // has an actual inline widget represented in the current child list.
        let completed_slots = inline.as_ref().filter(|_| !edges.is_empty()).map(|_| {
            layout
                .placeholders
                .iter()
                .filter(|box_| box_.rect.size.width > 0. && box_.rect.size.height > 0.)
                .map(|box_| box_.index)
                .collect::<FastHashSet<_>>()
        });
        let mut children_by_slot = FastHashMap::<usize, Vec<SemanticNodeId>>::default();
        for ((_, _, child), &semantic) in edges.iter().zip(child_ids.iter()) {
            let mut direct = *child;
            let mut owner = self.parent(direct);
            let slot = loop {
                match owner {
                    Some(owner) if owner != paragraph => {
                        direct = owner;
                    }
                    Some(_) => {
                        break inline.as_ref().and_then(|inline| {
                            let position = entry
                                .children
                                .iter()
                                .position(|&element| element == direct)?;
                            inline.slots.get(position).copied()
                        });
                    }
                    None => break None,
                }
                owner = self.parent(direct);
            };
            if let Some(slot) =
                slot.filter(|&slot| {
                    inline.as_ref().zip(completed_slots.as_ref()).is_some_and(
                        |(inline, completed)| completed.contains(&inline.placeholders[slot].index),
                    )
                })
            {
                children_by_slot.entry(slot).or_default().push(semantic);
            } else {
                // A truncated or zero-area placeholder exposes no inline
                // accessibility child, even if the widget remains mounted.
                changes.dropped.push(semantic);
            }
        }
        child_ids.clear();
        let mut old = self.take_paragraph_semantic_parts(paragraph).into_iter();
        let actions_blocked = self.pointer_actions_blocked(paragraph);
        let paint_clip = self.paragraph_ancestor_paint_clip(paragraph);
        let implicit_show_on_screen = self.has_scroll_ancestor(paragraph);
        let mut current = Vec::new();
        let mut current_direction = direction;
        for part in parts.iter() {
            let (bytes, label, identifier, attributes, gesture) = match part {
                ParagraphSemanticPart::Text {
                    bytes,
                    label,
                    identifier,
                    attributes,
                    gesture,
                } => (bytes, label, identifier, attributes, gesture),
                ParagraphSemanticPart::Placeholder(slot) => {
                    if let Some(nodes) = children_by_slot.get(slot) {
                        child_ids.extend(nodes.iter().copied());
                    }
                    continue;
                }
            };
            let Some((bounds, trailing_direction)) =
                paragraph_text_bounds(&layout, text, bytes, constraints, direction)
            else {
                continue;
            };
            // Flutter starts from the paragraph direction then carries the
            // final visual selection box's direction to the next fragment.
            let fragment_direction = current_direction;
            current_direction = trailing_direction;
            let active_gesture = gesture.as_ref().filter(|gesture| gesture.has_handler());
            let action = active_gesture.map(|gesture| match gesture.kind {
                TextSpanGestureKind::LongPress => SemanticActionKind::LongPress,
                TextSpanGestureKind::Tap | TextSpanGestureKind::DoubleTap => {
                    SemanticActionKind::Activate
                }
            });
            let mut blocked_user_actions = incular_semantics::BlockedSemanticActions::default();
            if actions_blocked && let Some(action) = action {
                blocked_user_actions.add(action);
            }
            let bounds = world.transform_rect_bbox(bounds);
            let hidden = paint_clip.is_some_and(|clip| !semantic_clip_overlaps(clip, bounds));
            let node = SemanticNode {
                id: parent,
                role: if active_gesture.is_some_and(|gesture| {
                    matches!(
                        gesture.kind,
                        TextSpanGestureKind::Tap | TextSpanGestureKind::DoubleTap
                    )
                }) {
                    SemanticRole::Link
                } else {
                    SemanticRole::Text
                },
                label: Some(label.clone()),
                value: None,
                description: None,
                bounds,
                state: SemanticState {
                    hidden,
                    implicit_show_on_screen,
                    // RenderEditable doesn't attach a span identifier to
                    // its generated nodes; RenderParagraph does.
                    identifier: (!editable).then(|| identifier.clone()).flatten(),
                    text_attributes: attributes.clone(),
                    text_direction: Some(fragment_direction),
                    blocked_user_actions,
                    ..SemanticState::default()
                },
                actions: action.filter(|_| !actions_blocked).into_iter().collect(),
                children: Vec::new(),
            };
            let id = if let Some(id) = old.next() {
                let _ = self.semantics.update(id, SemanticNode { id, ..node });
                id
            } else {
                self.semantics.insert(node)
            };
            self.paragraph_semantic_targets
                .insert(id, (paragraph, active_gesture.cloned()));
            current.push(id);
            child_ids.push(id);
        }
        changes.kept.extend(current.iter().copied());
        if !current.is_empty() {
            self.paragraph_semantic_nodes.insert(paragraph, current);
        }
    }
}

fn paragraph_text_bounds(
    layout: &TextLayout,
    text: &str,
    bytes: &std::ops::Range<usize>,
    constraints: Constraints,
    direction: TextDirection,
) -> Option<(Rect, TextDirection)> {
    let end = bytes.end.min(layout.retained_source_end());
    if bytes.start >= end {
        return None;
    }
    let rects = layout.tight_selection_boxes(incular_text::TextRange::new(bytes.start, end));
    let mut last = rects.last().map(|box_| (box_.rect, box_.direction));
    let (mut left, mut top, mut right, mut bottom) = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    let mut include = |rect: Rect| {
        left = left.min(rect.origin.x);
        top = top.min(rect.origin.y);
        right = right.max(rect.origin.x + rect.size.width);
        bottom = bottom.max(rect.origin.y + rect.size.height);
    };
    for box_ in rects {
        include(box_.rect);
    }

    // Flutter gives each selected hard separator a zero-width box at
    // the end of its own visual line. In particular, a sequence of blank
    // lines is still announced, but never gains clickable glyph width.
    if text
        .get(bytes.start..end)
        .is_some_and(|source| source.chars().any(is_hard_break))
    {
        let first = layout.lines.partition_point(|line| line.end <= bytes.start);
        for line in layout.lines[first..]
            .iter()
            .take_while(|line| line.start < end)
        {
            if line.end > end {
                break;
            }
            let suffix = text.get(line.start..line.end)?;
            let Some(ch) = suffix.chars().next_back().filter(|&ch| is_hard_break(ch)) else {
                continue;
            };
            let break_width = if suffix.ends_with("\r\n") {
                2
            } else {
                ch.len_utf8()
            };
            let break_start = line.end - break_width;
            if break_start < bytes.start {
                continue;
            }
            let x = line.offset
                + if direction == TextDirection::Ltr {
                    line.width
                } else {
                    0.
                };
            let font = layout.font_run_at(break_start).or_else(|| {
                (break_start > line.start)
                    .then(|| layout.font_run_at(break_start - 1))
                    .flatten()
            });
            let (y, height) = font.map_or((line.top, line.height), |font| {
                (line.baseline - font.caret_ascent, font.caret_height)
            });
            let gap = Rect::from_origin_size(Offset::new(x, y), Size::new(0., height));
            include(gap);

            // The rect order is by visual line, then visual horizontal
            // position. An RTL separator at the leading x of a nonempty
            // line precedes the nonempty selection boxes on that line.
            if last.is_none_or(|(rect, _)| {
                rect.origin.y + rect.size.height <= line.top
                    || (direction == TextDirection::Ltr
                        && rect.origin.y < line.top + line.height
                        && rect.origin.y + rect.size.height > line.top
                        && rect.origin.x + rect.size.width <= x)
            }) {
                last = Some((gap, direction));
            }
        }
    }
    let trailing_direction = last?.1;
    // Flutter pads the span range on each side for easier accessibility
    // targeting; the padding does not affect glyphs or pointer hit testing.
    let width = (right - left).min(constraints.max_width());
    let height = (bottom - top).min(constraints.max_height());
    let left = left.max(0.);
    let top = top.max(0.);
    let rounded_left = left.floor() - 4.;
    let rounded_top = top.floor() - 4.;
    let rounded_right = (left + width).ceil() + 4.;
    let rounded_bottom = (top + height).ceil() + 4.;
    Some((
        Rect::from_origin_size(
            Offset::new(rounded_left, rounded_top),
            Size::new(rounded_right - rounded_left, rounded_bottom - rounded_top),
        ),
        trailing_direction,
    ))
}

fn is_hard_break(ch: char) -> bool {
    matches!(
        ch,
        '\n' | '\r' | '\u{85}' | '\u{b}' | '\u{c}' | '\u{2028}' | '\u{2029}'
    )
}
