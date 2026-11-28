//! Selection commands addressed to an individual retained paragraph.
use super::*;
use crate::{SelectionEvent, SelectionExtendDirection, SelectionResult, TextGranularity};
use incular_text::{TextAffinity, TextBoundaryKind, TextSelection};

impl WidgetTree {
    /// Dispatches a rendering selection event to a mounted paragraph.
    /// The paragraph keeps its logical range while the owning selection area
    /// synchronizes selected content, highlight paint and handle geometry.
    pub fn dispatch_paragraph_selection_event(
        &mut self,
        paragraph: ElementId,
        event: SelectionEvent,
    ) -> Option<SelectionResult> {
        let area = self.selection_area_ancestor(paragraph)?;
        let len = self.selectable_text_value(paragraph)?.len();
        if len == 0 {
            return None;
        }
        match event {
            SelectionEvent::Clear => {
                let _ = self.selectable_text_clear_selection(paragraph);
                return Some(SelectionResult::None);
            }
            SelectionEvent::SelectAll => {
                self.selectable_text_select(paragraph, TextSelection::new(0, len));
                return Some(SelectionResult::None);
            }
            SelectionEvent::SelectWord { position } => {
                self.selectable_text_select_word_at(paragraph, position)?;
                return Some(SelectionResult::None);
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
            byte: if forward { 0 } else { len },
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
        let position = if edge.element == paragraph {
            *edge
        } else {
            initial
        };
        let (byte, affinity, result) = match event {
            SelectionEvent::GranularlyExtend { granularity, .. } => {
                self.extend_paragraph_granularly(position, forward, granularity)?
            }
            SelectionEvent::DirectionallyExtend { direction, dx, .. } => {
                if direction.vertical() && existing.is_none() {
                    return None;
                }
                self.extend_paragraph_directionally(position, direction, dx)?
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

    fn extend_paragraph_granularly(
        &self,
        position: StaticSelectionPoint,
        forward: bool,
        granularity: TextGranularity,
    ) -> Option<(usize, TextAffinity, SelectionResult)> {
        let paragraph = position.element;
        let text = self.selectable_text_value(paragraph)?;
        let len = text.len();
        let byte = text.floor_char_boundary(position.byte.min(len));
        if (forward && byte == len) || (!forward && byte == 0) {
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
                    len
                } else {
                    0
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
        Some((target, TextAffinity::Downstream, result))
    }

    fn extend_paragraph_directionally(
        &self,
        position: StaticSelectionPoint,
        direction: SelectionExtendDirection,
        dx: f32,
    ) -> Option<(usize, TextAffinity, SelectionResult)> {
        let paragraph = position.element;
        let render = self.render_id(paragraph)?;
        let node = self.renders.get(render.0)?;
        let layout = node.text_layout()?;
        let max_byte = self.selectable_text_value(paragraph)?.len();
        let Some(inverse) = self.render_world_transform(render).inverse() else {
            return Some((
                position.byte,
                position.affinity,
                movement_boundary(direction.forward()),
            ));
        };
        let x = inverse.transform_point(Offset::new(dx, 0.)).x;
        if !x.is_finite() {
            return None;
        }
        let line =
            super::text::line_for_caret(layout, position.byte.min(max_byte), position.affinity);
        let target_line = match direction {
            SelectionExtendDirection::PreviousLine if line == 0 => {
                return Some((0, TextAffinity::Downstream, SelectionResult::Previous));
            }
            SelectionExtendDirection::NextLine if line + 1 == layout.lines.len() => {
                return Some((max_byte, TextAffinity::Upstream, SelectionResult::Next));
            }
            SelectionExtendDirection::PreviousLine => line - 1,
            SelectionExtendDirection::NextLine => line + 1,
            SelectionExtendDirection::Forward | SelectionExtendDirection::Backward => line,
        };
        let (byte, affinity) = super::text::caret_for_line_position(layout, target_line, x);
        let byte = byte.min(max_byte);
        let result = if direction.vertical() && byte == 0 {
            SelectionResult::Previous
        } else if direction.vertical() && byte == max_byte {
            SelectionResult::Next
        } else {
            SelectionResult::End
        };
        Some((byte, affinity, result))
    }
}

const fn movement_boundary(forward: bool) -> SelectionResult {
    if forward {
        SelectionResult::Next
    } else {
        SelectionResult::Previous
    }
}
