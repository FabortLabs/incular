//! Selection commands addressed to an individual retained paragraph.
use super::*;
use crate::{SelectionEvent, SelectionExtendDirection, SelectionResult, TextGranularity};
use incular_rendering::SelectionUtils;
use incular_text::{BoxHeightStyle, BoxWidthStyle, TextAffinity, TextBoundaryKind, TextSelection};

impl WidgetTree {
    /// Selectable text fragments, in source order. A WidgetSpan is
    /// represented by its child, not by a selectable replacement character
    /// in the parent paragraph. These ranges use UTF-8 source bytes.
    #[must_use]
    pub fn paragraph_selection_fragments(&self, paragraph: ElementId) -> Option<Vec<TextRange>> {
        self.selection_area_ancestor(paragraph)?;
        let render = self.render_id(paragraph)?;
        let len = self.selectable_text_value(paragraph)?.len();
        Some(self.paragraph_fragment_ranges(render, len).collect())
    }

    /// Dispatches a selection event to one text fragment of a paragraph.
    /// Commands are bounded to the text on that side of any WidgetSpan.
    pub fn dispatch_paragraph_fragment_selection_event(
        &mut self,
        paragraph: ElementId,
        fragment: usize,
        event: SelectionEvent,
    ) -> Option<SelectionResult> {
        let render = self.render_id(paragraph)?;
        let len = self.selectable_text_value(paragraph)?.len();
        let bounds = self.paragraph_fragment_ranges(render, len).nth(fragment)?;
        self.dispatch_selection_in_paragraph_range(paragraph, bounds, event)
    }

    pub(super) fn paragraph_handle_owner(
        &self,
        paragraph: ElementId,
    ) -> Option<(ElementId, crate::SelectionAreaController)> {
        self.selection_area_ancestor(paragraph)?;
        let mut parent = self.parent(paragraph);
        while let Some(element) = parent {
            if let Some(controller) = self.selection_area_controller(element) {
                return Some((element, controller));
            }
            parent = self.parent(element);
        }
        None
    }

    /// Attaches optional composited handle links to one mounted selectable
    /// fragment. Both links are independent and add no visible decoration.
    /// Returns false when the target or fragment is not registered. Passing
    /// no links removes the binding.
    pub fn set_paragraph_fragment_handle_links(
        &mut self,
        paragraph: ElementId,
        fragment: usize,
        start: Option<incular_rendering::LayerLink>,
        end: Option<incular_rendering::LayerLink>,
    ) -> bool {
        use crate::render_object::{
            ParagraphHandleBinding, ParagraphHandleBindings, RenderFeatureState,
        };

        let Some((render, range, owner)) = (|| {
            let owner = self.paragraph_handle_owner(paragraph)?;
            let render = self.render_id(paragraph)?;
            let len = self.selectable_text_value(paragraph)?.len();
            let range = self.paragraph_fragment_ranges(render, len).nth(fragment)?;
            Some((render, range, owner))
        })() else {
            return false;
        };
        let Some(node) = self.renders.get_mut(render.0) else {
            return false;
        };
        let RenderFeatureState::Text(state) = &mut node.object.feature else {
            return false;
        };
        let links = [start, end];
        let previous = state
            .paragraph_handle_bindings()
            .filter(|bindings| bindings.owner == owner)
            .map_or(&[][..], |bindings| bindings.ranges.as_slice());
        let index = previous.iter().position(|binding| binding.range == range);
        if index.is_some_and(|index| previous[index].links == links)
            || (index.is_none() && links == [None, None])
        {
            return true;
        }
        let mut bindings = previous.to_vec();
        match (index, links == [None, None]) {
            (Some(index), true) => {
                bindings.remove(index);
            }
            (Some(index), false) => bindings[index].links = links,
            (None, false) => {
                bindings.push(ParagraphHandleBinding { range, links });
                bindings.compact_sort_by_key(|binding| binding.range.start);
            }
            (None, true) => unreachable!(),
        }
        state.set_paragraph_handle_bindings((!bindings.is_empty()).then(|| {
            Rc::new(ParagraphHandleBindings {
                owner,
                ranges: bindings,
            })
        }));
        self.mark_render_paint(render);
        true
    }

    pub(super) fn paragraph_fragment_ranges(
        &self,
        render: RenderObjectId,
        len: usize,
    ) -> impl Iterator<Item = TextRange> + '_ {
        let boxes = match self.renders.get(render.0).map(|node| node.object.kind()) {
            Some(RenderKind::Text {
                inline: Some(inline),
                ..
            }) => &inline.placeholders[..],
            _ => &[],
        };
        boxes
            .iter()
            .map(|placeholder| placeholder.index)
            .chain(std::iter::once(len))
            .scan(0, move |start, end| {
                let end = end.min(len);
                let fragment = TextRange::new((*start).min(end), end);
                *start = (end + '\u{fffc}'.len_utf8()).min(len);
                Some(fragment)
            })
            .filter(|range| range.start < range.end)
    }

    /// Dispatches a rendering selection event to a mounted paragraph.
    /// The paragraph keeps its logical range while the owning selection area
    /// synchronizes selected content, highlight paint and handle geometry.
    pub fn dispatch_paragraph_selection_event(
        &mut self,
        paragraph: ElementId,
        event: SelectionEvent,
    ) -> Option<SelectionResult> {
        let len = self.selectable_text_value(paragraph)?.len();
        self.dispatch_selection_in_paragraph_range(paragraph, TextRange::new(0, len), event)
    }

    fn dispatch_selection_in_paragraph_range(
        &mut self,
        paragraph: ElementId,
        bounds: TextRange,
        event: SelectionEvent,
    ) -> Option<SelectionResult> {
        let area = self.selection_area_ancestor(paragraph)?;
        if bounds.start == bounds.end {
            return None;
        }
        match event {
            SelectionEvent::Clear => {
                let _ = self.selectable_text_clear_selection(paragraph);
                return Some(SelectionResult::None);
            }
            SelectionEvent::SelectAll => {
                self.selectable_text_select(
                    paragraph,
                    TextSelection::new(bounds.start, bounds.end),
                );
                return Some(SelectionResult::None);
            }
            SelectionEvent::CharacterEdgeUpdate { position, is_end }
            | SelectionEvent::WordEdgeUpdate { position, is_end } => {
                let by_word = matches!(event, SelectionEvent::WordEdgeUpdate { .. });
                let result = self.update_paragraph_pointer_edge(
                    area, paragraph, bounds, position, is_end, by_word,
                )?;
                return Some(result);
            }
            SelectionEvent::SelectWord { position } => {
                let (byte, affinity) =
                    self.selectable_text_affinity_position_at(paragraph, position)?;
                let within_fragment = match affinity {
                    TextAffinity::Downstream => (bounds.start..bounds.end).contains(&byte),
                    TextAffinity::Upstream => bounds.start < byte && byte <= bounds.end,
                };
                if within_fragment
                    && self.paragraph_selection_contains_position(paragraph, byte, affinity)
                {
                    return Some(SelectionResult::End);
                }
                let word = self.selectable_text_word_at(paragraph, position)?;
                if word.start() < bounds.start && word.end() <= bounds.start {
                    return Some(SelectionResult::Previous);
                }
                if word.start() >= bounds.end && word.end() > bounds.end {
                    return Some(SelectionResult::Next);
                }
                let from = word.start().clamp(bounds.start, bounds.end);
                let to = word.end().clamp(bounds.start, bounds.end);
                let selection = StaticSelection {
                    area,
                    anchor: StaticSelectionPoint {
                        element: paragraph,
                        byte: from,
                        affinity: TextAffinity::Downstream,
                    },
                    extent: StaticSelectionPoint {
                        element: paragraph,
                        byte: to,
                        affinity: TextAffinity::Upstream,
                    },
                };
                self.static_selections.insert(area, selection);
                self.paragraph_word_origins
                    .insert(area, (paragraph, bounds, selection));
                self.sync_static_selection(area);
                return Some(SelectionResult::End);
            }
            SelectionEvent::SelectParagraph { position, absorb } => {
                if absorb {
                    return self
                        .selectable_text_select(
                            paragraph,
                            TextSelection::new(bounds.start, bounds.end),
                        )
                        .then_some(SelectionResult::Next);
                }
                let logical = self.selectable_text_paragraph_at(paragraph, position)?;
                let (start, end) = (logical.start(), logical.end());
                if start < bounds.start && end <= bounds.start {
                    return Some(SelectionResult::Previous);
                }
                if start >= bounds.end && end > bounds.end {
                    return Some(SelectionResult::Next);
                }
                return self
                    .selectable_text_select(
                        paragraph,
                        TextSelection::new(start.max(bounds.start), end.min(bounds.end)),
                    )
                    .then_some(if end > bounds.end {
                        SelectionResult::Next
                    } else {
                        SelectionResult::End
                    });
            }
            _ => {}
        }

        let (forward, is_end) = match event {
            SelectionEvent::GranularlyExtend {
                forward, is_end, ..
            } => (forward, is_end),
            SelectionEvent::DirectionallyExtend {
                direction, is_end, ..
            } => (direction.forward(), is_end),
            _ => unreachable!("non-extend events returned above"),
        };
        let initial = StaticSelectionPoint {
            element: paragraph,
            byte: if forward { bounds.start } else { bounds.end },
            affinity: if forward {
                TextAffinity::Downstream
            } else {
                TextAffinity::Upstream
            },
        };
        let existing = self.static_selections.get(&area).copied();
        let mut selection = existing.unwrap_or(StaticSelection {
            area,
            anchor: initial,
            extent: initial,
        });
        let edge = if is_end {
            &mut selection.extent
        } else {
            &mut selection.anchor
        };
        let position =
            if edge.element == paragraph && (bounds.start..=bounds.end).contains(&edge.byte) {
                *edge
            } else {
                initial
            };
        let (byte, affinity, result) = match event {
            SelectionEvent::GranularlyExtend { granularity, .. } => {
                self.extend_paragraph_granularly(position, bounds, forward, granularity)?
            }
            SelectionEvent::DirectionallyExtend { direction, dx, .. } => {
                if direction.vertical() && existing.is_none() {
                    return None;
                }
                self.extend_paragraph_directionally(position, bounds, direction, dx)?
            }
            _ => unreachable!("non-extend events returned above"),
        };
        *edge = StaticSelectionPoint {
            element: paragraph,
            byte,
            affinity,
        };
        self.static_selections.insert(area, selection);
        self.sync_static_selection(area);
        Some(result)
    }

    fn update_paragraph_pointer_edge(
        &mut self,
        area: ElementId,
        paragraph: ElementId,
        bounds: TextRange,
        position: Offset,
        is_end: bool,
        by_word: bool,
    ) -> Option<SelectionResult> {
        let (mut edge, relative, empty) =
            self.paragraph_pointer_hit(paragraph, bounds, position)?;
        let existing = self.static_selections.get(&area).copied();
        let mut stationary = existing.map(|range| if is_end { range.anchor } else { range.extent });
        if stationary.is_none() {
            stationary = self
                .pending_pointer_selection_edges
                .remove(&area)
                .filter(|(point, was_end)| {
                    *was_end != is_end
                        && self.selection_area_ancestor(point.element) == Some(area)
                        && self
                            .selectable_text_value(point.element)
                            .is_some_and(|value| value.is_char_boundary(point.byte))
                })
                .map(|(point, _)| point);
        }
        let origin = self
            .paragraph_word_origins
            .get(&area)
            .copied()
            .filter(|&(_, _, previous)| Some(previous) == existing);
        if by_word && !empty {
            let text = self.selectable_text_value(paragraph)?;
            let target = (relative == SelectionResult::End)
                .then(|| word_points(text, bounds, edge))
                .flatten();
            if let Some(other) = stationary
                .filter(|p| p.element == paragraph && (bounds.start..=bounds.end).contains(&p.byte))
            {
                let before = edge.byte < other.byte;
                let at_other = edge.byte == other.byte;
                let started_here = origin.is_some_and(|(element, fragment, _)| {
                    element == paragraph && fragment == bounds
                });
                if started_here && let Some(previous) = existing {
                    let inverted = previous.anchor.byte > previous.extent.byte;
                    let crosses = if is_end {
                        before
                    } else {
                        edge.byte > other.byte
                    };
                    let swap = if target.is_some() || !is_end {
                        !at_other && inverted != crosses
                    } else {
                        at_other || inverted != crosses
                    };
                    if swap && let Some((start, end)) = word_points(text, bounds, other) {
                        stationary = Some(if target.is_some() {
                            if other.byte == start.byte { end } else { start }
                        } else if inverted == is_end {
                            start
                        } else {
                            end
                        });
                    }
                    if let Some((start, end)) = target {
                        edge = if at_other {
                            if is_end {
                                previous.extent
                            } else {
                                previous.anchor
                            }
                        } else if before {
                            start
                        } else {
                            end
                        };
                    }
                } else if let Some((start, end)) = target {
                    edge = if before { start } else { end };
                }
            } else if let Some((start, end)) = target {
                // With no opposite edge in the fragment, choose the nearer
                // word boundary and break ties toward its logical end.
                let old = edge.byte;
                edge = if utf16_distance(text, start.byte, old)
                    < utf16_distance(text, end.byte, old)
                {
                    start
                } else {
                    end
                };
            }
        }
        let result = if empty {
            relative
        } else if edge.byte == bounds.end {
            SelectionResult::Next
        } else if edge.byte == bounds.start {
            SelectionResult::Previous
        } else {
            relative
        };
        let Some(opposite) = stationary else {
            self.pending_pointer_selection_edges
                .insert(area, (edge, is_end));
            return Some(result);
        };
        let (anchor, extent) = if is_end {
            (opposite, edge)
        } else {
            (edge, opposite)
        };
        let selection = StaticSelection {
            area,
            anchor,
            extent,
        };
        self.static_selections.insert(area, selection);
        if let Some((element, fragment, _)) = origin {
            self.paragraph_word_origins
                .insert(area, (element, fragment, selection));
        }
        self.sync_static_selection(area);
        Some(result)
    }

    fn paragraph_pointer_hit(
        &mut self,
        paragraph: ElementId,
        bounds: TextRange,
        position: Offset,
    ) -> Option<(StaticSelectionPoint, SelectionResult, bool)> {
        let render = self.render_id(paragraph)?;
        let local = self.text_local_pointer_position(render, position, None)?;
        if !local.x.is_finite() || !local.y.is_finite() {
            return None;
        }
        let rect = self
            .paragraph_selection_boxes_with_style(
                paragraph,
                bounds,
                BoxHeightStyle::Max,
                BoxWidthStyle::Tight,
            )?
            .into_iter()
            .map(|text_box| text_box.rect)
            .reduce(|a, b| {
                let origin = Offset::new(a.origin.x.min(b.origin.x), a.origin.y.min(b.origin.y));
                let right = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
                let bottom = (a.origin.y + a.size.height).max(b.origin.y + b.size.height);
                Rect::from_origin_size(origin, Size::new(right - origin.x, bottom - origin.y))
            });
        let rect = match rect {
            Some(rect) => rect,
            None => {
                let (origin, height) = self.paragraph_caret_metrics(
                    paragraph,
                    bounds.start,
                    TextAffinity::Downstream,
                    0.,
                )?;
                Rect::from_origin_size(origin, Size::new(0., height))
            }
        };
        let relative = SelectionUtils::get_result_based_on_rect(rect, local);
        let node = self.renders.get(render.0)?;
        let RenderKind::Text { text_direction, .. } = node.object.kind() else {
            return None;
        };
        let empty = rect.size.width == 0. || rect.size.height == 0.;
        let (byte, affinity) = if empty {
            if relative == SelectionResult::Next {
                (bounds.end, TextAffinity::Downstream)
            } else {
                (bounds.start, TextAffinity::Upstream)
            }
        } else {
            let adjusted = SelectionUtils::adjust_drag_offset(rect, local, *text_direction);
            let caret = node.text_layout()?.closest_text_position(adjusted);
            (caret.offset.clamp(bounds.start, bounds.end), caret.affinity)
        };
        Some((
            StaticSelectionPoint {
                element: paragraph,
                byte,
                affinity,
            },
            relative,
            empty,
        ))
    }

    pub(super) fn extend_paragraph_granularly(
        &self,
        position: StaticSelectionPoint,
        bounds: TextRange,
        forward: bool,
        granularity: TextGranularity,
    ) -> Option<(usize, TextAffinity, SelectionResult)> {
        let paragraph = position.element;
        let text = self.selectable_text_value(paragraph)?;
        let byte = text.floor_char_boundary(position.byte.clamp(bounds.start, bounds.end));
        if (forward && byte == bounds.end) || (!forward && byte == bounds.start) {
            return Some((byte, position.affinity, movement_boundary(forward)));
        }
        let target = match granularity {
            TextGranularity::Character => {
                TextBoundaryKind::Character.move_beyond(text, byte, forward)
            }
            TextGranularity::Word => TextBoundaryKind::Word.move_beyond(text, byte, forward),
            TextGranularity::Paragraph => {
                TextBoundaryKind::Paragraph.move_beyond(text, byte, forward)
            }
            TextGranularity::Document => {
                if forward {
                    bounds.end
                } else {
                    bounds.start
                }
            }
            TextGranularity::Line => {
                let layout = self
                    .renders
                    .get(self.render_id(paragraph)?.0)?
                    .text_layout()?;
                super::text::line_boundary(layout, text, byte, position.affinity, forward, false)?.0
            }
        };
        let result = if granularity == TextGranularity::Document {
            movement_boundary(forward)
        } else {
            SelectionResult::End
        };
        Some((
            target.clamp(bounds.start, bounds.end),
            TextAffinity::Downstream,
            result,
        ))
    }

    pub(super) fn extend_paragraph_directionally(
        &self,
        position: StaticSelectionPoint,
        bounds: TextRange,
        direction: SelectionExtendDirection,
        dx: f32,
    ) -> Option<(usize, TextAffinity, SelectionResult)> {
        let paragraph = position.element;
        let render = self.render_id(paragraph)?;
        let node = self.renders.get(render.0)?;
        let layout = node.text_layout()?;
        // The directional command applies the inverse 4×4 to the view
        // baseline at y=z=0. Unlike a pointer hit, it does not unproject
        // onto the paragraph's local z=0 plane.
        let Some(inverse) = self
            .render_world_paint_matrix_with_wheel_projection(render, true)
            .inverse()
        else {
            return Some((
                position.byte,
                position.affinity,
                movement_boundary(direction.forward()),
            ));
        };
        let x = inverse
            .transform_point(incular_core::Point64::new(f64::from(dx), 0.))
            .x as f32;
        if !x.is_finite() {
            return None;
        }
        let line = super::text::line_for_caret(
            layout,
            position.byte.clamp(bounds.start, bounds.end),
            position.affinity,
        );
        let target_line = match direction {
            SelectionExtendDirection::PreviousLine if line == 0 => {
                return Some((
                    bounds.start,
                    TextAffinity::Downstream,
                    SelectionResult::Previous,
                ));
            }
            SelectionExtendDirection::NextLine if line + 1 == layout.lines.len() => {
                return Some((bounds.end, TextAffinity::Upstream, SelectionResult::Next));
            }
            SelectionExtendDirection::PreviousLine => line - 1,
            SelectionExtendDirection::NextLine => line + 1,
            SelectionExtendDirection::Forward | SelectionExtendDirection::Backward => line,
        };
        let (byte, affinity) = super::text::caret_for_line_position(layout, target_line, x);
        let byte = byte.clamp(bounds.start, bounds.end);
        let result = if direction.vertical() && byte == bounds.start {
            SelectionResult::Previous
        } else if direction.vertical() && byte == bounds.end {
            SelectionResult::Next
        } else {
            SelectionResult::End
        };
        Some((byte, affinity, result))
    }
}

fn word_points(
    text: &str,
    fragment: TextRange,
    hit: StaticSelectionPoint,
) -> Option<(StaticSelectionPoint, StaticSelectionPoint)> {
    let probe = match hit.affinity {
        TextAffinity::Downstream => hit.byte,
        TextAffinity::Upstream => text
            .get(..hit.byte)?
            .char_indices()
            .next_back()
            .map_or(0, |(offset, _)| offset),
    };
    let (start, end) = incular_text::word_boundary_at(text, probe);
    if (start < fragment.start && end <= fragment.start)
        || (start >= fragment.end && end > fragment.end)
    {
        return None;
    }
    Some((
        StaticSelectionPoint {
            byte: start.max(fragment.start),
            affinity: TextAffinity::Downstream,
            ..hit
        },
        StaticSelectionPoint {
            byte: end.min(fragment.end),
            affinity: TextAffinity::Upstream,
            ..hit
        },
    ))
}

fn utf16_distance(text: &str, a: usize, b: usize) -> usize {
    text[a.min(b)..a.max(b)].encode_utf16().count()
}

const fn movement_boundary(forward: bool) -> SelectionResult {
    if forward {
        SelectionResult::Next
    } else {
        SelectionResult::Previous
    }
}
