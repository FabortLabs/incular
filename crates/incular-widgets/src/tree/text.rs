//! Text-field editing, selectable text, caret geometry, and static selection.

use super::selection_order::{ScreenSelectable, sort_in_screen_order};
use super::*;
use crate::render_object::{FieldLayout, VerticalCaretRun};
use crate::selection::{
    SelectedContentRange, SelectionGeometry, SelectionHandleType, SelectionPoint, SelectionStatus,
    TextSelectionPoint,
};
use incular_rendering::{SelectionResult, SelectionUtils};
use incular_text::{LineBoundary, TextBoundaryKind, TextGeometry};
use std::borrow::Cow;

#[derive(Clone, Copy)]
enum VerticalStep {
    Lines(usize),
    Page,
}

type SelectionProxyRange = (ElementId, std::ops::Range<usize>);

#[derive(Clone, Copy)]
enum EditableCaret {
    Visual,
    ImeAnchor,
}

/// The application callback that failed during a text input event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextEditingCallback {
    EditingComplete,
    Submitted,
    AppPrivateCommand,
    ContentInserted,
    SelectionChanged,
    SelectionHandleTapped,
    Changed,
    InputFormatter,
    LiveTextInput,
}

/// A caught application callback or host input failure, preserving its message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextEditingCallbackError {
    pub callback: TextEditingCallback,
    pub message: String,
}

fn run_editing_callback(
    kind: TextEditingCallback,
    callback: impl FnOnce(),
    report: &mut impl FnMut(TextEditingCallbackError),
) {
    call_editing_callback(kind, callback, report);
}

pub(super) fn call_editing_callback<T>(
    kind: TextEditingCallback,
    callback: impl FnOnce() -> T,
    report: &mut impl FnMut(TextEditingCallbackError),
) -> Option<T> {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    match catch_unwind(AssertUnwindSafe(callback)) {
        Ok(value) => Some(value),
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("non-string panic payload")
                .to_owned();
            report(TextEditingCallbackError {
                callback: kind,
                message,
            });
            None
        }
    }
}

impl WidgetTree {
    /// Drains errors from editor callbacks that execute within a controller edit.
    #[doc(hidden)]
    pub fn take_text_editing_callback_errors(&self) -> Vec<TextEditingCallbackError> {
        std::mem::take(&mut *self.text_editing_callback_errors.borrow_mut())
    }
}

/// Flutter's `RenderEditable._caretMargin`: the cursor and the one-pixel gap
/// after it. Layout subtracts it from the width the paragraph aligns within.
pub(super) fn editable_caret_margin(field: &TextFieldRender) -> f32 {
    field.cursor_width + 1.
}

/// Multiline editing scrolls vertically, so its horizontally wrapped
/// paragraph keeps the caret inside the content width even when the text
/// shaper reports advances for unbroken trailing spaces past that edge.
/// Single-line caret positions remain scrollable on the horizontal axis.
pub(super) fn editable_caret_x(field: &TextFieldRender, width: f32, x: f32) -> f32 {
    if field.multiline {
        let limit =
            (width - field.content_padding.horizontal() - editable_caret_margin(field)).max(0.);
        x.clamp(0., limit)
    } else if field.has_normalized_rtl_line() {
        x.max(0.)
    } else {
        x
    }
}

/// Includes the invisible one-pixel gap and caret width in the scrollable
/// content, even if the glyphs alone fit.
pub(super) fn editable_horizontal_max_scroll(
    field: &TextFieldRender,
    layout: &impl TextGeometry,
    viewport: f32,
) -> f32 {
    let width = layout.get_line(0).map_or(0., |line| line.width());
    (width + editable_caret_margin(field) - viewport).max(0.)
}

/// The cursor's painted size and vertical alignment. The IME anchor also
/// uses these dimensions, even when the visual caret is not painted.
pub(super) fn editable_cursor_rect(
    field: &TextFieldRender,
    origin: Offset,
    line_height: f32,
    apple_view: Option<(incular_core::Transform, f64)>,
) -> Rect {
    let height = field.cursor_height.unwrap_or(line_height).max(0.)
        + if apple_view.is_some() { 2. } else { 0. };
    // When the caret is taller than its line, the signed offset evenly
    // distributes the overflow above and below the line's center.
    let mut local = Offset::new(origin.x, origin.y + (line_height - height) * 0.5);
    if let Some((world, pixel_ratio)) = apple_view {
        let global = world.transform_point(local);
        let correction = |coordinate: f32| {
            if !coordinate.is_finite() || !pixel_ratio.is_finite() || pixel_ratio <= 0. {
                return 0.;
            }
            let coordinate = f64::from(coordinate);
            (((coordinate * pixel_ratio).round() / pixel_ratio) - coordinate) as f32
        };
        local = local + Offset::new(correction(global.x), correction(global.y));
    }
    Rect::from_origin_size(local, Size::new(field.cursor_width.max(0.), height))
}

impl WidgetTree {
    pub(super) fn editable_apple_view(
        &self,
        render: RenderObjectId,
    ) -> Option<(incular_core::Transform, f64)> {
        self.editable_target_platform.is_apple().then(|| {
            (
                self.render_world_transform(render),
                self.environment.scale_factor,
            )
        })
    }

    #[doc(hidden)]
    pub fn set_editable_target_platform(&mut self, target: incular_config::TargetPlatform) -> bool {
        use incular_config::TargetPlatform;
        let previous = self.editable_target_platform;
        let caret_changed = previous.is_apple() != target.is_apple();
        let fragment_mode_changed =
            (previous == TargetPlatform::MacOs) != (target == TargetPlatform::MacOs);
        let autocorrect_changed = !cfg!(target_arch = "wasm32")
            && (previous == TargetPlatform::Ios) != (target == TargetPlatform::Ios)
            && self.elements.iter().any(|(_, element)| {
                matches!(element.widget.kind(), WidgetKind::TextField(spec)
                    if spec.autocorrect_for(previous) != spec.autocorrect_for(target))
            });
        self.editable_target_platform = target;
        let mut changed = (caret_changed && self.repaint_editable_carets()) || autocorrect_changed;
        if fragment_mode_changed {
            let rich_fields: Vec<_> = self
                .renders
                .iter()
                .filter_map(|(id, node)| {
                    matches!(node.object.kind(), RenderKind::TextField(field)
                    if field.read_only && field.literal_spans.as_ref().is_some_and(
                        |spans| spans.semantics.fragments.is_some()))
                    .then_some(RenderObjectId(id))
                })
                .collect();
            changed |= !rich_fields.is_empty();
            for id in rich_fields {
                self.mark_render_semantics(id, SemanticsDirty::Subtree);
            }
        }
        changed
    }

    pub(super) fn repaint_editable_carets(&mut self) -> bool {
        let fields: Vec<_> = self
            .renders
            .iter()
            .filter_map(|(id, render)| {
                matches!(render.object.kind(), RenderKind::TextField(_))
                    .then_some(RenderObjectId(id))
            })
            .collect();
        for &field in &fields {
            self.mark_render_paint(field);
        }
        !fields.is_empty()
    }
}

pub(super) fn editable_vertical_max_scroll(layout: &impl TextGeometry, viewport: f32) -> f32 {
    (layout.metrics().size.height - viewport).max(0.)
}

pub(super) fn reveal_horizontal_caret(
    current: f32,
    caret_left: f32,
    caret_width: f32,
    viewport: f32,
) -> f32 {
    if caret_width >= viewport {
        // A caret wider than the viewport cannot be fully visible; center it.
        caret_left + (caret_width - viewport) * 0.5
    } else {
        current.clamp(caret_left + (caret_width - viewport), caret_left)
    }
}

impl TextFieldRender {
    pub(in crate::tree) fn has_normalized_rtl_line(&self) -> bool {
        !self.multiline
            && self.text_direction == TextDirection::Rtl
            && self.fixed_scroll_offset.is_none()
    }

    /// Resolves the externally controlled displacement without changing the
    /// automatic viewport's saved scroll position.
    pub(in crate::tree) fn scroll_offset(&self, x: f32, y: f32) -> Offset {
        match self.fixed_scroll_offset {
            Some(offset) if self.multiline => Offset::new(0., offset),
            Some(offset) => Offset::new(offset, 0.),
            None => match &self.scroll_controller {
                Some(controller) if self.multiline => Offset::new(0., controller.offset()),
                Some(controller) => Offset::new(controller.offset(), 0.),
                None => Offset::new(x, y),
            },
        }
    }

    pub(in crate::tree) fn implicit_scroll_enabled(&self) -> bool {
        self.allow_implicit_caret_scrolling
            && self
                .scroll_physics
                .is_none_or(|physics| physics.allows_implicit_scrolling())
    }
}

/// Offset from editable-local coordinates to the painted inline content.
pub(super) fn editable_inline_origin(node: &RenderNode, field: &TextFieldRender) -> Option<Offset> {
    field.inline.as_ref()?;
    let state = node.text_field_state()?;
    let layout = node.text_layout()?;
    let scroll = field.scroll_offset(state.scroll_x, state.scroll_y);
    let top = text_field_content_top(
        field,
        node.size.height,
        layout.metrics.line_height,
        field.content_padding,
    );
    Some(Offset::new(
        field.content_padding.left - scroll.x,
        top - scroll.y,
    ))
}

pub(super) fn editable_content_clip(
    field: &TextFieldRender,
    layout: &impl TextGeometry,
    size: Size,
    scroll: Offset,
) -> Option<Rect> {
    if field.clip_behavior == Clip::None {
        return None;
    }
    let padding = field.content_padding;
    let width = (size.width - padding.horizontal()).max(0.);
    let overflowing = if field.multiline {
        editable_vertical_max_scroll(layout, (size.height - padding.vertical()).max(0.)) > 0.
    } else {
        editable_horizontal_max_scroll(field, layout, width) > 0.
    };
    (overflowing || scroll != Offset::ZERO).then(|| {
        Rect::from_origin_size(Offset::new(padding.left, 0.), Size::new(width, size.height))
    })
}

/// Finds the first or last visual selection box without allocating boxes for
/// the entire highlight. In a visually contiguous RTL run the logical start
/// is its right edge and the logical end is its left edge.
fn editor_selection_edge(
    layout: &impl TextGeometry,
    start: usize,
    end: usize,
    first: bool,
) -> Option<(f32, f32, f32, TextDirection)> {
    use incular_text::{TextClusterSpan, TextLineRef};

    fn line_edge(
        line: TextLineRef<'_>,
        spans: impl Iterator<Item = TextClusterSpan>,
        start: usize,
        end: usize,
        first: bool,
    ) -> Option<(f32, f32, f32, TextDirection)> {
        let mut spans = spans.filter(|span| {
            let range = span.range();
            range.start >= start && range.end <= end && span.left < span.right
        });
        let edge = spans.next()?;
        let mut x = match (first, edge.is_rtl()) {
            (true, false) | (false, true) => edge.left,
            _ => edge.right,
        };
        // For RTL the outer edge of the box is the opposite edge of one
        // cluster, so continue through the remaining contiguous clusters.
        if edge.is_rtl() {
            for next in spans {
                let (adjacent, outward) = if first {
                    (next.left, next.right)
                } else {
                    (next.right, next.left)
                };
                if !next.is_rtl() || (adjacent - x).abs() > 1e-3 {
                    break;
                }
                x = outward;
            }
        }
        let height = line.shaped().height;
        let direction = if edge.is_rtl() {
            TextDirection::Rtl
        } else {
            TextDirection::Ltr
        };
        Some((x, line.top() + height, height, direction))
    }

    if start >= end {
        return None;
    }
    let indices = layout.line_for_offset(start)..=layout.line_for_offset(end - 1);
    if first {
        indices
            .filter_map(|index| layout.get_line(index))
            .find_map(|line| line_edge(line, line.clusters(), start, end, true))
    } else {
        indices
            .rev()
            .filter_map(|index| layout.get_line(index))
            .find_map(|line| line_edge(line, line.clusters().rev(), start, end, false))
    }
}

pub(super) fn editable_cursor_alpha(base_alpha: u8, opacity: f32) -> u8 {
    f32::from(base_alpha).min(opacity * 255.0).round() as u8
}

/// Local editable geometry used by the native floating-caret gesture.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct FloatingCaretGeometry {
    pub caret: Rect,
    pub preferred_height: f32,
    pub minimum: Offset,
    pub maximum: Offset,
    pub world: incular_core::Transform,
    apple: bool,
}

impl FloatingCaretGeometry {
    /// Returns the floating prototype at a viewport-local drag offset.
    /// Unlike the ordinary caret, this position is not translated by scroll.
    #[must_use]
    pub fn floating_rect_at(&self, offset: Offset, inflation: f32) -> Rect {
        let size = self.caret.size;
        // RenderEditable paints from the platform's raw prototype, not
        // from the resolved regular caret rectangle. Inflation then adds
        // half a pixel on each horizontal edge and one on each vertical edge.
        let (prototype_top, prototype_height) = if self.apple {
            (0., size.height)
        } else {
            (2., size.height - 4.)
        };
        Rect::from_origin_size(
            offset + Offset::new(-0.5 * inflation, prototype_top - inflation),
            Size::new(
                size.width + inflation,
                (prototype_height + 2. * inflation).max(0.),
            ),
        )
    }
}

impl WidgetTree {
    #[doc(hidden)]
    pub fn floating_caret_geometry(
        &self,
        id: ElementId,
        offset: usize,
        affinity: incular_text::TextAffinity,
    ) -> Option<FloatingCaretGeometry> {
        let (render, caret) =
            self.text_field_local_offset_rect_with(id, offset, affinity, EditableCaret::ImeAnchor)?;
        let node = self.renders.get(render.0)?;
        let layout = node.field_layout()?;
        let metrics = layout.metrics();
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let padding = field.content_padding;
        let top = text_field_content_top(field, node.size.height, metrics.line_height, padding);
        let minimum = Offset::new(padding.left - 4., top - 4.);
        let viewport_width = (node.size.width - padding.horizontal()).max(0.);
        // A force-line editor lays out its paragraph to the viewport minus
        // the caret margin, even when the visible glyphs occupy less space.
        // Ignoring that minimum cuts off the trailing whitespace at a wrap.
        let paragraph_width = metrics
            .size
            .width
            .max((viewport_width - editable_caret_margin(field)).max(0.));
        let viewport_height = (node.size.height - top - padding.bottom).max(0.);
        Some(FloatingCaretGeometry {
            caret,
            preferred_height: metrics.line_height,
            minimum,
            maximum: Offset::new(
                padding.left + viewport_width.min(paragraph_width) + 4.,
                (top + viewport_height.min(metrics.size.height) - metrics.line_height + 5.)
                    .max(minimum.y),
            ),
            world: self.render_world_transform(render),
            apple: self.editable_target_platform.is_apple(),
        })
    }

    #[doc(hidden)]
    pub fn set_floating_caret(&mut self, id: ElementId, rect: Option<Rect>) {
        self.set_floating_caret_with_anchor(id, rect, None);
    }

    #[doc(hidden)]
    pub fn set_floating_caret_with_anchor(
        &mut self,
        id: ElementId,
        rect: Option<Rect>,
        anchor: Option<(usize, incular_text::TextAffinity)>,
    ) {
        let cursor = rect.map(|rect| crate::render_object::FloatingCaretPaint { rect, anchor });
        let Some(render) = self.render_id(id) else {
            return;
        };
        let Some(state) = self
            .renders
            .get(render.0)
            .and_then(|node| node.text_field_state())
        else {
            return;
        };
        if state.floating_cursor != cursor {
            self.text_field_state_live_mut(render).floating_cursor = cursor;
            self.mark_render_paint(render);
        }
    }

    /// Sets the editor's host autocorrection prompt using exact UTF-16 offsets.
    #[doc(hidden)]
    pub fn set_autocorrection_prompt(&mut self, id: ElementId, start: usize, end: usize) -> bool {
        let Some(render) = self.render_id(id) else {
            return false;
        };
        let Some(controller) = self.text_controller(id) else {
            return false;
        };
        let range = controller.with_value(|value| {
            let byte_at = |units| {
                let byte = incular_text::byte_offset_at_utf16_boundary(&value.text, units);
                (utf16_units(&value.text[..byte]) == units).then_some(byte)
            };
            let (start, end) = (byte_at(start)?, byte_at(end)?);
            (start <= end).then(|| TextRange::new(start, end))
        });
        let Some(range) = range else {
            return false;
        };
        let revision = controller.revisions().0;
        let prompt = Some((controller, revision, range));
        if self.text_field_state_live(render).autocorrection_prompt != prompt {
            self.text_field_state_live_mut(render).autocorrection_prompt = prompt;
            self.mark_render_paint(render);
        }
        true
    }

    /// Samples the focused editor's caret before paint, returning the next
    /// deadline only while blinking. No paragraph layout is invalidated.
    #[doc(hidden)]
    pub fn sample_focused_cursor(
        &mut self,
        id: ElementId,
        now: Instant,
        deterministic: bool,
    ) -> Option<Instant> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let state = node.text_field_state()?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let previous = state.cursor_frame;
        let eligible = state.focused
            && state.floating_cursor.is_none()
            && field.show_cursor
            && field
                .controller
                .selection_if_set()
                .is_some_and(TextSelection::is_collapsed)
            && !self.animation_muted(id);
        let (frame, deadline) = if !eligible {
            (CursorFrame::Hidden, None)
        } else if deterministic {
            (CursorFrame::Steady(field.cursor_color.alpha), None)
        } else {
            if !matches!(previous, CursorFrame::Blinking(_)) {
                field.controller.restart_caret_clock(now);
            }
            let (opacity, deadline) = field
                .controller
                .caret_blink_sample(now, field.cursor_opacity_animates);
            (
                CursorFrame::Blinking(editable_cursor_alpha(field.cursor_color.alpha, opacity)),
                deadline,
            )
        };
        if frame != previous {
            self.text_field_state_live_mut(render).cursor_frame = frame;
            if frame.sampled_alpha() != previous.sampled_alpha() {
                self.mark_render_paint(render);
            }
        }
        deadline
    }

    /// The typography resolved for the mounted editor's text and strut.
    #[doc(hidden)]
    #[must_use]
    pub fn editable_resolved_typography(
        &self,
        id: ElementId,
    ) -> Option<(&TextStyle, Option<&incular_text::StrutStyle>)> {
        match self.render_object_kind(self.render_id(id)?)? {
            RenderKind::TextField(field) => Some((&field.style, field.strut.as_deref())),
            _ => None,
        }
    }

    /// Returns the optional height behavior from the retained editor.
    /// The outer option is absent for a stale or non-editor element.
    #[must_use]
    pub fn text_field_height_behavior(
        &self,
        element: ElementId,
    ) -> Option<Option<incular_text::TextHeightBehavior>> {
        match self.render_object_kind(self.render_id(element)?)? {
            RenderKind::TextField(field) => Some(field.text_height_behavior),
            _ => None,
        }
    }

    #[must_use]
    pub fn text_field_at(&self, point: Offset) -> Option<ElementId> {
        let hit = self
            .hit_test(point)
            .and_then(|render| self.element_for_render(render))?;
        self.text_field_ancestor(hit)
    }
    /// [`Self::text_field_at`] for a hit test the caller already ran.
    #[must_use]
    pub fn text_field_for_hit(&self, hit: &PointerHitTest) -> Option<ElementId> {
        let hit = hit
            .target()
            .and_then(|render| self.element_for_render(render))?;
        self.text_field_ancestor(hit)
    }
    pub fn set_focused(
        &mut self,
        id: ElementId,
        focused: bool,
        now: Instant,
    ) -> Result<(), TreeError> {
        let interaction = self.elements.get(id.0).and_then(|element| {
            let WidgetKind::Button(spec) = element.widget.kind() else {
                return None;
            };
            spec.interaction.clone()
        });
        let render = self.render_id(id).ok_or(TreeError::MissingElement(id))?;
        let node = self.render_live_mut(render, "retained render must remain live");
        let mut repaint = false;
        let mut changed_editor_focus = false;
        let mut editor_geometry_changed = false;
        if let Some(button) = node.button_state_mut() {
            let changed = button.focused != focused;
            button.focused = focused;
            button.visual = if button.pressed {
                ButtonState::Pressed
            } else if button.focused {
                ButtonState::Focused
            } else if button.hovered {
                ButtonState::Hovered
            } else {
                ButtonState::Normal
            };
            if changed {
                let snapshot = crate::internal::ActionInteractionState {
                    hovered: button.hovered,
                    pressed: button.pressed,
                    focused: button.focused,
                };
                repaint = true;
                if let Some(interaction) = interaction {
                    interaction.update(snapshot);
                }
            }
        }
        if node
            .text_field_state()
            .is_some_and(|state| state.focused != focused)
        {
            let state = node.text_field_state_mut().expect("text field state");
            state.focused = focused;
            state.cursor_frame = CursorFrame::Unmanaged;
            if !focused {
                state.autocorrection_prompt = None;
                editor_geometry_changed = state.handwriting_placeholder_from_end.take().is_some();
                editor_geometry_changed |= state.retire_password_echo();
            }
            repaint = true;
            changed_editor_focus = true;
            if let RenderKind::TextField(field) = node.object.kind() {
                editor_geometry_changed |= !field.read_only
                    && !field.obscure_text
                    && (field
                        .controller
                        .with_value(|value| value.composing.is_some())
                        || field.controller.preedit().is_some());
                if focused {
                    // EditableText._handleFocusChanged: gaining focus with an
                    // invalid selection collapses it at the end of the text.
                    field.controller.collapse_unset_selection();
                    field.controller.reset_caret(now);
                }
            }
        }
        if node
            .selectable_text_state()
            .is_some_and(|state| state.focused != focused)
        {
            node.selectable_text_state_mut()
                .expect("selectable text state")
                .focused = focused;
            repaint = true;
        }
        if changed_editor_focus {
            self.set_editor_sliver_keep_alive(id, focused);
        }
        if editor_geometry_changed {
            self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
        } else if repaint {
            self.mark_render_paint(render);
        }
        Ok(())
    }
    /// Mounted editors, including unfocused retained fields.
    #[doc(hidden)]
    pub fn text_field_elements(&self) -> impl Iterator<Item = ElementId> + '_ {
        self.tracked.text_fields.iter().copied()
    }

    /// The retained editor set or its attached controller can change
    /// only when mounting or rebuilding. Offset-only frames need not
    /// visit every editor.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_history_epoch(&self) -> (u64, u64) {
        (self.diagnostics.mounts, self.diagnostics.rebuilds)
    }

    #[must_use]
    pub fn is_text_field(&self, id: ElementId) -> bool {
        self.elements
            .get(id.0)
            .is_some_and(|element| matches!(element.widget.kind(), WidgetKind::TextField(_)))
    }

    /// The bounds used to clip an overflowing editor's content, in the
    /// editor's local coordinates. No bounds are returned for `Clip::None`
    /// or a fitting, unscrolled editor.
    #[must_use]
    pub fn editable_approximate_paint_clip(&self, id: ElementId) -> Option<Rect> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let layout = node.field_layout()?;
        let state = self.text_field_state_live(render);
        editable_content_clip(
            field,
            &layout,
            node.size,
            field.scroll_offset(state.scroll_x, state.scroll_y),
        )
    }

    /// Where the paragraph that shows `text` is inside `within`. Test
    /// automation aims at it where a node's label is of several parts.
    #[doc(hidden)]
    #[must_use]
    pub fn text_bounds_within(&self, within: ElementId, text: &str) -> Option<Rect> {
        let mut pending = vec![within];
        while let Some(id) = pending.pop() {
            let entry = self.elements.get(id.0)?;
            if matches!(entry.widget.kind(), WidgetKind::Text { text: shown, .. } if shown == text)
            {
                return self.element_bounds(id);
            }
            pending.extend(entry.children.iter().rev().copied());
        }
        None
    }

    /// The placeholder (hint) text of a text field, when it has one. Test
    /// automation finds fields by it, the way a user reads an empty field.
    #[must_use]
    pub fn text_field_placeholder(&self, id: ElementId) -> Option<&str> {
        match self.elements.get(id.0)?.widget.kind() {
            WidgetKind::TextField(spec) if !spec.placeholder.is_empty() => Some(&spec.placeholder),
            _ => None,
        }
    }

    /// Returns whether the field is currently allowed to mutate its
    /// controller through keyboard/IME input.  Read-only fields intentionally
    /// remain focusable so selection and copy still work, while disabled
    /// fields are not editable or focusable.
    #[must_use]
    pub fn text_field_is_editable(&self, id: ElementId) -> bool {
        self.elements.get(id.0).is_some_and(|element| {
            matches!(element.widget.kind(), WidgetKind::TextField(spec) if spec.enabled && !spec.read_only)
        })
    }

    /// The widget's selection flag for keyboard actions. Pointer and native
    /// selection use the stricter flag on the input traits.
    #[must_use]
    pub fn text_field_keyboard_selection_enabled(&self, id: ElementId) -> bool {
        self.elements.get(id.0).is_some_and(|element| {
            matches!(
                element.widget.kind(),
                WidgetKind::TextField(spec) if spec.enabled && spec.keyboard_selection_enabled
            )
        })
    }

    /// Returns the currently configured selection repair policy for an
    /// editable field and the controller to which it applies.
    #[doc(hidden)]
    pub fn editable_focus_selection_policy(
        &self,
        id: ElementId,
        platform_default: bool,
    ) -> Option<(TextEditingController, bool)> {
        let element = self.elements.get(id.0)?;
        let WidgetKind::TextField(spec) = element.widget.kind() else {
            return None;
        };
        let select_all = !spec.multiline
            && spec.keyboard_selection_enabled
            && spec.select_all_on_focus.unwrap_or(platform_default);
        Some((spec.controller.clone(), select_all))
    }

    #[must_use]
    pub fn text_field_is_read_only(&self, id: ElementId) -> bool {
        self.elements.get(id.0).is_some_and(|element| {
            matches!(element.widget.kind(), WidgetKind::TextField(spec) if spec.enabled && spec.read_only)
        })
    }
    #[must_use]
    pub fn is_multiline_text_field(&self, id: ElementId) -> bool {
        self.elements.get(id.0).is_some_and(
            |element| matches!(element.widget.kind(), WidgetKind::TextField(spec) if spec.multiline),
        )
    }
    /// Flutter's `VerticalCaretMovementRun.moveNext`/`movePrevious` for a
    /// single line. Returns `false` when there is no adjacent line (single-line
    /// fields and the first/last line), where Flutter's vertical action moves
    /// the caret to the document edge instead.
    pub fn text_field_move_vertical(&mut self, id: ElementId, down: bool, extend: bool) -> bool {
        self.text_field_move_lines(id, down, 1, extend)
    }

    /// Estimates how many average-height lines fit in a page. The keyboard
    /// page action uses the actual distance between laid-out baselines.
    #[must_use]
    pub fn text_field_page_lines(&self, id: ElementId) -> usize {
        let Some(node) = self
            .render_id(id)
            .and_then(|render| self.renders.get(render.0))
        else {
            return 1;
        };
        let Some(layout) = node.field_layout() else {
            return 1;
        };
        let line_height = layout.metrics().line_height;
        if line_height <= 0. {
            return 1;
        }
        ((node.size.height / line_height).ceil() as usize).max(1)
    }

    /// Moves the caret `lines` lines up or down, keeping the preferred
    /// column and clamping to the first/last line. Returns false when
    /// there is no adjacent line.
    pub fn text_field_move_lines(
        &mut self,
        id: ElementId,
        down: bool,
        lines: usize,
        extend: bool,
    ) -> bool {
        self.move_text_field_vertically(id, down, VerticalStep::Lines(lines), extend, false)
    }

    /// Moves within a laid-out editor or falls back to its document edge
    /// without losing the visual line and column of the current run.
    #[doc(hidden)]
    pub fn text_field_move_vertical_shortcut(
        &mut self,
        id: ElementId,
        down: bool,
        page: bool,
        extend: bool,
    ) -> bool {
        let step = if page {
            VerticalStep::Page
        } else {
            VerticalStep::Lines(1)
        };
        self.move_text_field_vertically(id, down, step, extend, true)
    }

    fn move_text_field_vertically(
        &mut self,
        id: ElementId,
        down: bool,
        step: VerticalStep,
        extend: bool,
        document_edge: bool,
    ) -> bool {
        let Some(render) = self.render_id(id) else {
            return false;
        };
        let Some(node) = self.renders.get(render.0) else {
            return false;
        };
        let (RenderKind::TextField(field), Some(layout), Some(state)) = (
            node.object.kind(),
            node.field_layout(),
            node.text_field_state(),
        ) else {
            return false;
        };
        if !field.multiline || layout.line_count() == 0 {
            return false;
        }
        let controller = field.controller.clone();
        let revision = controller.editing_revision();
        let selection = controller.selection();
        let mask = field.obscure_text.then_some(field.obscuring_character);
        let (line, x) = if let Some(run) = state
            .vertical_caret_run
            .filter(|run| run.selection_revision == revision)
        {
            (run.line, run.x)
        } else {
            let affinity = selection.extent_affinity(controller.caret_affinity());
            let display = text_field_display_offset(&controller, selection.extent, mask, &layout);
            let line = line_for_caret(&layout, display, affinity);
            let x = line_caret_x_for_affinity(&layout, line, display, affinity);
            (line, editable_caret_x(field, node.size.width, x))
        };
        let last = layout.line_count() - 1;
        let target_line = match step {
            VerticalStep::Lines(lines) if down => line.saturating_add(lines).min(last),
            VerticalStep::Lines(lines) => line.saturating_sub(lines),
            VerticalStep::Page => vertical_page_target(&layout, line, node.size.height, down),
        };
        let (target, affinity) = if target_line == line {
            if !document_edge {
                return false;
            }
            let edge = if down { controller.text_len() } else { 0 };
            (edge, incular_text::TextAffinity::Downstream)
        } else {
            let (display, affinity) = caret_for_line_position(&layout, target_line, x);
            (
                text_field_source_offset(
                    &controller,
                    layout.masked_byte_for_display(display),
                    affinity,
                    mask,
                ),
                affinity,
            )
        };
        controller.move_cursor_with_affinity(target, affinity, extend);
        let proposed = if extend {
            TextSelection::new(selection.base, target)
        } else {
            TextSelection::collapsed(target)
        };
        let run = (controller.selection() == proposed).then(|| VerticalCaretRun {
            selection_revision: controller.editing_revision(),
            line: target_line,
            x,
        });
        if let Some(state) = self
            .renders
            .get_mut(render.0)
            .and_then(|node| node.text_field_state_mut())
        {
            state.vertical_caret_run = run;
        }
        self.mark_render_paint(render);
        true
    }

    /// Moves a text-field caret by visual screen order. Logical UTF-8 order is
    /// not sufficient for bidi paragraphs because the next screen stop can
    /// have a smaller byte offset.
    pub fn text_field_move_horizontal(&mut self, id: ElementId, right: bool, extend: bool) -> bool {
        let Some(render) = self.render_id(id) else {
            return false;
        };
        let Some(node) = self.renders.get(render.0) else {
            return false;
        };
        let RenderKind::TextField(field) = node.object.kind() else {
            return false;
        };
        let controller = &field.controller;
        let Some(layout) = node.field_layout() else {
            return false;
        };
        if right {
            controller.move_right_visual(&layout, extend);
        } else {
            controller.move_left_visual(&layout, extend);
        }
        self.mark_render_paint(render);
        true
    }
    /// Flutter's `EditableTextState._showCaretOnScreen`: scrolls the field's
    /// ancestor viewports, innermost first, so the caret or selection box inflated by
    /// `scroll_padding` is visible, as `RenderViewportBase.showInViewport`
    /// does (to its leading edge when scrolled past it, else to its trailing
    /// edge when short of it). Flutter animates for 100 ms; this jumps.
    /// Returns whether any viewport moved.
    pub fn text_field_show_caret_on_screen(&self, id: ElementId) -> bool {
        let Some(element) = self.elements.get(id.0) else {
            return false;
        };
        let WidgetKind::TextField(spec) = element.widget.kind() else {
            return false;
        };
        let Some(selection) = spec.controller.selection_if_set() else {
            return false;
        };
        let mut padding = spec.scroll_padding;
        if let Some(handles) = &spec.selection_handles {
            padding.bottom = padding.bottom.max(handles.caret_reveal_bottom_clearance());
        }
        let Some(target) = self
            .editable_local_selection_extent_rect(id, selection)
            .or_else(|| {
                self.editable_local_caret_rect(
                    id,
                    selection.extent,
                    spec.controller.caret_affinity(),
                )
            })
            .and_then(|rect| padding.inflate_rect(rect))
        else {
            return false;
        };
        // Automatic caret reveal follows the same implicit-scrolling policy
        // and pinned sliver geometry as every other ShowOnScreen request.
        crate::Scrollable::show_on_screen(self, id, crate::ShowOnScreen::new().rect(target)) != 0
    }
    /// Marks this selection's private editor scroll as already settled.
    /// An explicit selection command can change its range without moving
    /// the edit viewport. A later value, range, focus or size change still
    /// follows the normal automatic reveal policy.
    #[doc(hidden)]
    pub fn preserve_editable_selection_scroll(&mut self, id: ElementId) {
        let Some(render) = self.render_id(id) else {
            return;
        };
        let Some(node) = self.renders.get(render.0) else {
            return;
        };
        let (RenderKind::TextField(field), Some(state)) =
            (node.object.kind(), node.text_field_state())
        else {
            return;
        };
        let key = (
            field.controller.revisions().0,
            field.controller.selection(),
            state.focused,
            node.size,
        );
        self.text_field_state_live_mut(render).revealed = Some(key);
    }

    /// Flutter's `EditableTextState._scrollToDocumentBoundary`: brings the
    /// start or end of the text into view without moving the selection.
    pub fn text_field_scroll_to_document_boundary(&mut self, id: ElementId, forward: bool) -> bool {
        let Some(controller) = self.text_controller(id) else {
            return false;
        };
        let offset = if forward { controller.text_len() } else { 0 };
        self.scroll_text_field_to_position(id, offset, incular_text::TextAffinity::Downstream)
    }

    /// Flutter's EditableText.bringIntoView: make a specific text position
    /// visible without focusing the editor or moving its selection. The
    /// inner edit viewport scrolls first, then its enclosing viewports.
    pub fn text_field_bring_position_into_view(
        &mut self,
        id: ElementId,
        offset: usize,
        affinity: incular_text::TextAffinity,
    ) -> bool {
        let Some(WidgetKind::TextField(spec)) =
            self.elements.get(id.0).map(|element| element.widget.kind())
        else {
            return false;
        };
        if !spec.controller.is_char_boundary(offset) {
            return false;
        }
        let moved = spec.allow_implicit_caret_scrolling
            && spec
                .scroll_physics
                .is_none_or(|physics| physics.allows_implicit_scrolling())
            && self.scroll_text_field_to_position(id, offset, affinity);
        let outer_moved = self
            .editable_local_caret_rect(id, offset, affinity)
            .is_some_and(|rect| {
                crate::Scrollable::show_on_screen(self, id, crate::ShowOnScreen::new().rect(rect))
                    != 0
            });
        moved || outer_moved
    }

    fn scroll_text_field_to_position(
        &mut self,
        id: ElementId,
        offset: usize,
        affinity: incular_text::TextAffinity,
    ) -> bool {
        let Some(render) = self.render_id(id) else {
            return false;
        };
        let Some(node) = self.renders.get(render.0) else {
            return false;
        };
        let RenderKind::TextField(field) = node.object.kind() else {
            return false;
        };
        if field.fixed_scroll_offset.is_some() {
            return false;
        }
        let Some(layout) = node.field_layout() else {
            return false;
        };
        let empty = field.controller.text_len() == 0;
        let normalized_rtl = field.has_normalized_rtl_line();
        let (caret, caret_y, caret_height) = text_field_caret_geometry_with_origin(
            &layout,
            offset,
            affinity,
            empty,
            field,
            if normalized_rtl {
                CaretOrigin::Painted
            } else {
                CaretOrigin::Logical
            },
        );
        let size = node.size;
        let multiline = field.multiline;
        let available = (size.width - field.content_padding.horizontal()).max(0.);
        let viewport = (size.height - field.content_padding.vertical()).max(0.);
        let state = self.text_field_state_live(render);
        let mut target = field.scroll_offset(state.scroll_x, state.scroll_y);
        if multiline {
            if caret_y < target.y {
                target.y = caret_y;
            } else if caret_y + caret_height - target.y > viewport {
                target.y = caret_y + caret_height - viewport;
            }
        } else {
            target.x = reveal_horizontal_caret(
                target.x,
                editable_caret_x(field, size.width, caret),
                field.cursor_width,
                available,
            )
            .clamp(
                0.,
                editable_horizontal_max_scroll(field, &layout, available),
            );
        }
        self.update_editor_scroll(render, target)
    }

    /// Commits an explicit scroll request for either the private position
    /// or the live supplied controller. Do not mutate an unattached or
    /// replacement owner's position when the widget has not yet laid out.
    fn update_editor_scroll(&mut self, render: RenderObjectId, target: Offset) -> bool {
        let RenderKind::TextField(field) =
            self.render_live(render, "mounted editable").object.kind()
        else {
            return false;
        };
        let changed = if let Some(scroll) = field.scroll_controller.clone() {
            if !self
                .element_for_render(render)
                .is_some_and(|element| self.viewport_lease_live(element, &scroll))
            {
                return false;
            }
            let offset = if field.multiline { target.y } else { target.x };
            let offset = offset.clamp(scroll.min_offset(), scroll.max_offset());
            // Do not replace an active scroll when nothing actually moves.
            scroll.offset() != offset && scroll.jump_to(offset)
        } else {
            let state = self.text_field_state_live_mut(render);
            let changed = state.scroll_x != target.x || state.scroll_y != target.y;
            state.scroll_x = target.x;
            state.scroll_y = target.y;
            changed
        };
        if changed {
            self.mark_render_paint(render);
        }
        changed
    }

    /// Flutter's `EditableTextState._scroll` for a page `ScrollIntent`: a
    /// single-line field jumps to its maximum scroll extent; a multiline one
    /// scrolls by 0.8 of its viewport (`ScrollAction`'s page increment)
    /// toward `forward`, clamped to its extent. The selection stays.
    pub fn text_field_scroll_page(&mut self, id: ElementId, forward: bool) -> bool {
        let Some(render) = self.render_id(id) else {
            return false;
        };
        let Some(node) = self.renders.get(render.0) else {
            return false;
        };
        let RenderKind::TextField(field) = node.object.kind() else {
            return false;
        };
        if field.fixed_scroll_offset.is_some() {
            return false;
        }
        let Some(layout) = node.field_layout() else {
            return false;
        };
        let size = node.size;
        let state = self.text_field_state_live(render);
        let mut target = field.scroll_offset(state.scroll_x, state.scroll_y);
        if field.multiline {
            let viewport = (size.height - field.content_padding.vertical()).max(0.);
            let max = editable_vertical_max_scroll(&layout, viewport);
            if max == 0. {
                return false;
            }
            let increment = 0.8 * viewport;
            let current = target.y;
            let page = if forward {
                current + increment
            } else {
                current - increment
            };
            target.y = page.clamp(0., max);
        } else {
            let available = (size.width - field.content_padding.horizontal()).max(0.);
            let max = if field.text_direction == TextDirection::Ltr {
                editable_horizontal_max_scroll(field, &layout, available)
            } else {
                let (left, right) = layout.lines().fold(
                    (f32::INFINITY, f32::NEG_INFINITY),
                    |(left, right), line| {
                        (
                            left.min(line.offset()),
                            right.max(line.offset() + line.width()),
                        )
                    },
                );
                if right - left > available {
                    right - available
                } else {
                    0.
                }
            };
            target.x = max;
        }
        self.update_editor_scroll(render, target)
    }
    /// The editor's maximum scroll extent in content pixels, after layout.
    /// Limited-line editors use the full wrapped document height, not the
    /// height of the visible lines. Single-line editors use the caret tail.
    #[must_use]
    pub fn editable_max_scroll_extent(&self, id: ElementId) -> Option<f32> {
        let node = self.renders.get(self.render_id(id)?.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let state = node.text_field_state()?;
        if node.dirty.contains(DirtyFlags::LAYOUT)
            || field.controller.revisions() != (state.content_revision, state.visual_revision)
        {
            return None;
        }
        let layout = node.field_layout()?;
        let padding = field.content_padding;
        Some(if field.multiline {
            let viewport = (node.size.height - padding.vertical()).max(0.);
            editable_vertical_max_scroll(&layout, viewport)
        } else {
            let viewport = (node.size.width - padding.horizontal()).max(0.);
            editable_horizontal_max_scroll(field, &layout, viewport)
        })
    }

    /// The retained editor's configured scroll and handle drag origin.
    #[doc(hidden)]
    pub fn editable_drag_start_behavior(
        &self,
        id: ElementId,
    ) -> Option<incular_core::DragStartBehavior> {
        match self.elements.get(id.0)?.widget.kind() {
            WidgetKind::TextField(spec) => Some(spec.drag_start_behavior),
            _ => None,
        }
    }

    /// Axis of a laid-out editor's freely scrollable private viewport.
    #[doc(hidden)]
    pub fn editable_drag_scroll_axis(&self, id: ElementId) -> Option<Axis> {
        self.editable_touch_scroll_axis(id, false)
    }

    /// Axis that accepts a finger drag, including iOS's default single-line
    /// restriction. Explicit physics can replace that default.
    #[doc(hidden)]
    pub fn editable_touch_scroll_axis(&self, id: ElementId, ios: bool) -> Option<Axis> {
        let node = self.renders.get(self.render_id(id)?.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        if field.fixed_scroll_offset.is_some()
            || (ios && !field.multiline && field.scroll_physics.is_none())
        {
            return None;
        }
        let max = self.editable_max_scroll_extent(id)?;
        let physics = self.editable_scroll_physics(id, field, ios);
        (max > 0. && physics.should_accept_user_offset(0., 0., max)).then_some(if field.multiline {
            Axis::Vertical
        } else {
            Axis::Horizontal
        })
    }

    fn editable_scroll_physics(
        &self,
        id: ElementId,
        field: &TextFieldRender,
        ios: bool,
    ) -> incular_scroll::ScrollPhysics {
        let ambient = self
            .elements
            .get(id.0)
            .and_then(|element| {
                element
                    .render_context
                    .read_shared::<crate::ScrollBehavior>()
            })
            .map_or_else(
                || {
                    let mut fallback = crate::ScrollBehavior::new();
                    if ios {
                        fallback = fallback.platform(incular_config::TargetPlatform::Ios);
                    }
                    fallback.get_scroll_physics()
                },
                |behavior| behavior.get_scroll_physics(),
            );
        field
            .scroll_physics
            .map_or(ambient, |physics| physics.apply_to(ambient))
    }

    /// Captures the editor's inverse hit mapping for the whole contact.
    #[doc(hidden)]
    #[must_use]
    pub fn editable_scroll_pointer_mapping(&self, id: ElementId) -> Option<PointerLocalTransform> {
        self.pointer_listener_mapping(self.render_id(id)?)
    }

    /// Applies two view-space points using the current editor hit mapping.
    #[doc(hidden)]
    pub fn editable_drag_scroll(
        &mut self,
        id: ElementId,
        axis: Axis,
        from: Offset,
        to: Offset,
    ) -> bool {
        let Some(mapping) = self.editable_scroll_pointer_mapping(id) else {
            return false;
        };
        let (Some(from), Some(to)) = (mapping.map_point(from), mapping.map_point(to)) else {
            return false;
        };
        self.editable_drag_scroll_by(id, axis, from - to)
    }

    /// Applies a drag delta already expressed in the editor's private viewport.
    #[doc(hidden)]
    pub fn editable_drag_scroll_by(&mut self, id: ElementId, axis: Axis, local: Offset) -> bool {
        let delta = if axis.is_vertical() { local.y } else { local.x };
        if !delta.is_finite() || self.editable_drag_scroll_axis(id) != Some(axis) {
            return false;
        }
        let Some(render) = self.render_id(id) else {
            return false;
        };
        let Some(maximum) = self.editable_max_scroll_extent(id) else {
            return false;
        };
        let RenderKind::TextField(field) =
            self.render_live(render, "mounted editable").object.kind()
        else {
            return false;
        };
        let state = self.text_field_state_live(render);
        let mut target = field.scroll_offset(state.scroll_x, state.scroll_y);
        let offset = if axis.is_vertical() {
            &mut target.y
        } else {
            &mut target.x
        };
        *offset = (*offset + delta).clamp(0., maximum);
        self.update_editor_scroll(render, target)
    }

    /// Snapshot and retained position identity for a vertical editor fling.
    #[doc(hidden)]
    pub fn editable_vertical_fling_position(
        &self,
        id: ElementId,
    ) -> Option<(
        incular_scroll::ScrollMetrics,
        incular_scroll::ScrollPhysics,
        Option<ScrollController>,
    )> {
        if self.editable_touch_scroll_axis(id, true)? != Axis::Vertical {
            return None;
        }
        let element = self.elements.get(id.0)?;
        let node = self.renders.get(element.render.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let position = field.scroll_controller.as_ref();
        if position.is_some_and(|position| !self.viewport_lease_live(id, position)) {
            return None;
        }
        let physics = self.editable_scroll_physics(id, field, true);
        let state = self.text_field_state_live(element.render);
        Some((
            incular_scroll::ScrollMetrics {
                pixels: field.scroll_offset(state.scroll_x, state.scroll_y).y,
                min_scroll_extent: 0.,
                max_scroll_extent: self.editable_max_scroll_extent(id)?,
                viewport_dimension: (node.size.height - field.content_padding.vertical()).max(0.),
                axis: Axis::Vertical,
                axis_direction: incular_config::AxisDirection::Down,
                device_pixel_ratio: self.environment.scale_factor as f32,
                page_viewport_fraction: None,
            },
            physics,
            position.cloned(),
        ))
    }

    /// Applies a bounded pixel sample to the mounted editor's existing position.
    #[doc(hidden)]
    pub fn apply_editable_vertical_fling_sample(&mut self, id: ElementId, pixels: f32) -> bool {
        if !pixels.is_finite() {
            return false;
        }
        let Some(render) = self.render_id(id) else {
            return false;
        };
        let Some(maximum) = self.editable_max_scroll_extent(id) else {
            return false;
        };
        let Some(mut target) = self.text_field_scroll_offset(id) else {
            return false;
        };
        target.y = pixels.clamp(0., maximum);
        self.update_editor_scroll(render, target)
    }

    /// The text field's current scroll offsets in content pixels.
    #[must_use]
    pub fn text_field_scroll_offset(&self, id: ElementId) -> Option<Offset> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let state = node.text_field_state()?;
        Some(field.scroll_offset(state.scroll_x, state.scroll_y))
    }
    /// Flutter's `_moveToTextBoundary` over `LineBoundary`
    /// (`editable_text.dart`): the line start (backward) or end excluding a
    /// hard break (forward) of the line holding `offset`, as a position with
    /// its affinity. An upstream caret belongs to the grapheme before it.
    ///
    /// With `continues_at_wrap` (Home/End on Windows and Android) a caret
    /// sitting at a soft wrap first re-associates with the neighbouring line,
    /// so repeated presses keep moving. `None` means the field has no layout
    /// yet; callers then use the document edge.
    #[must_use]
    pub fn text_field_line_boundary(
        &self,
        id: ElementId,
        offset: usize,
        affinity: incular_text::TextAffinity,
        forward: bool,
        continues_at_wrap: bool,
    ) -> Option<(usize, incular_text::TextAffinity)> {
        let node = self.renders.get(self.render_id(id)?.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let layout = node.field_layout()?;
        line_boundary(
            &layout,
            &field.controller.text(),
            offset,
            affinity,
            forward,
            continues_at_wrap,
        )
    }

    pub fn text_field_move_line_edge(&mut self, id: ElementId, end: bool, extend: bool) -> bool {
        let Some(render) = self.render_id(id) else {
            return false;
        };
        let Some(node) = self.renders.get(render.0) else {
            return false;
        };
        let RenderKind::TextField(field) = node.object.kind() else {
            return false;
        };
        if !field.multiline {
            return false;
        }
        let controller = field.controller.clone();
        let selection = controller.selection();
        let Some((target, affinity)) = self.text_field_line_boundary(
            id,
            selection.extent,
            controller.caret_affinity(),
            end,
            false,
        ) else {
            return false;
        };
        controller.move_cursor_with_affinity(target, affinity, extend);
        self.mark_render_paint(render);
        true
    }
    pub fn text_field_set_caret(
        &mut self,
        id: ElementId,
        point: Offset,
        extend: bool,
        now: Instant,
    ) -> bool {
        let Some((index, affinity, obscured_unit)) = self.text_field_precise_position_at(id, point)
        else {
            return false;
        };
        let Some(render) = self.render_id(id) else {
            return false;
        };
        let Some(RenderKind::TextField(field)) =
            self.renders.get(render.0).map(|node| node.object.kind())
        else {
            return false;
        };
        let controller = field.controller.clone();
        if !extend && let Some(unit) = obscured_unit {
            controller.set_flutter_caret_utf16(unit, affinity);
        } else {
            let previous = controller.selection();
            controller.set_selection_with_affinity(
                if extend {
                    TextSelection {
                        base: previous.base,
                        extent: index,
                    }
                } else {
                    TextSelection::collapsed(index)
                },
                affinity,
            );
        }
        controller.reset_caret(now);
        self.mark_render_paint(render);
        true
    }

    /// Literal display text of a retained editable (Flutter RenderEditable
    /// plainText). This does not substitute a span's accessibility label.
    #[must_use]
    pub fn text_field_plain_text(&self, id: ElementId) -> Option<String> {
        let node = self.renders.get(self.render_id(id)?.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let obscuring = field.obscure_text.then_some(field.obscuring_character);
        Some(with_text_field_display(
            &field.controller,
            &field.placeholder,
            obscuring,
            str::to_owned,
        ))
    }

    /// The text position under the view point `point` in a field (Flutter's
    /// `RenderEditable.getPositionForPoint`), clamped to the text.
    #[must_use]
    pub fn text_field_position_at(
        &self,
        id: ElementId,
        point: Offset,
    ) -> Option<(usize, incular_text::TextAffinity)> {
        self.text_field_precise_position_at(id, point)
            .map(|(byte, affinity, _)| (byte, affinity))
    }

    fn text_field_precise_position_at(
        &self,
        id: ElementId,
        point: Offset,
    ) -> Option<(usize, incular_text::TextAffinity, Option<usize>)> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let point = self.unscrolled_editable_point(render, node, field, point)?;
        Self::editable_position_in_content(node, field, point)
    }

    /// Captures a pointer origin in the editable's content coordinate
    /// system, before its own viewport or any ancestor scrolls.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_drag_anchor(&self, id: ElementId, point: Offset) -> Option<Offset> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        self.unscrolled_editable_point(render, node, field, point)
    }

    /// Reads the live paragraph at an earlier content-space drag origin.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_position_at_drag_anchor(
        &self,
        id: ElementId,
        anchor: Offset,
    ) -> Option<(usize, incular_text::TextAffinity)> {
        let node = self.renders.get(self.render_id(id)?.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        Self::editable_position_in_content(node, field, anchor)
            .map(|(byte, affinity, _)| (byte, affinity))
    }

    // Once hit routing finds the text, character positions follow its
    // paint plane. Do not fall back to an unprojected point if that
    // projection itself has no inverse.
    pub(super) fn text_local_pointer_position(
        &self,
        render: RenderObjectId,
        point: Offset,
        affine_fallback: Option<Offset>,
    ) -> Option<Offset> {
        if self.has_projective_paint_ancestor(render, true) {
            let world = self.render_world_paint_matrix_with_wheel_projection(render, true);
            let local = world.unproject_xy_plane(incular_core::Point64::new(
                f64::from(point.x),
                f64::from(point.y),
            ))?;
            return Some(Offset::new(local.x as f32, local.y as f32));
        }
        self.render_world_transform(render)
            .inverse_transform_point(point)
            .or(affine_fallback)
    }

    fn unscrolled_editable_point(
        &self,
        render: RenderObjectId,
        node: &RenderNode,
        field: &TextFieldRender,
        point: Offset,
    ) -> Option<Offset> {
        let state = node.text_field_state()?;
        let scroll = field.scroll_offset(state.scroll_x, state.scroll_y);
        let padding = field.content_padding;
        let local = self.text_local_pointer_position(render, point, None)?;
        Some(Offset::new(
            local.x - padding.left + scroll.x,
            local.y - if field.multiline { padding.top } else { 0. } + scroll.y,
        ))
    }

    fn editable_position_in_content(
        node: &RenderNode,
        field: &TextFieldRender,
        point: Offset,
    ) -> Option<(usize, incular_text::TextAffinity, Option<usize>)> {
        let Offset { x, y } = point;
        let layout = node.field_layout();
        let mask = field.obscure_text.then_some(field.obscuring_character);
        if !x.is_finite()
            || !y.is_finite()
            || layout.as_ref().is_some_and(|layout| {
                let height = layout.metrics().line_height;
                !height.is_finite() || height <= 0.
            })
        {
            return None;
        }
        let (index, affinity) =
            layout
                .as_ref()
                .map_or((0, incular_text::TextAffinity::Downstream), |layout| {
                    let line_index = (y / layout.metrics().line_height).floor().max(0.) as usize;
                    let line_index = line_index.min(layout.line_count().saturating_sub(1));
                    layout
                        .get_line(line_index)
                        .map_or((0, incular_text::TextAffinity::Downstream), |_| {
                            caret_for_line_position(layout, line_index, x)
                        })
                });
        let index = layout
            .as_ref()
            .map_or(index, |layout| layout.masked_byte_for_display(index));
        Some((
            text_field_source_offset(&field.controller, index, affinity, mask),
            affinity,
            mask.filter(|_| field.controller.preedit().is_none())
                .map(|mask| index / mask.len_utf8()),
        ))
    }

    /// Snaps a selection-handle drag to whole lines in the editable's live
    /// local coordinate system, then returns the projected global Y. An
    /// unmeasurable viewport yields no update, not a synthetic offset.
    #[doc(hidden)]
    #[must_use]
    pub fn editable_handle_drag_y(
        &self,
        id: ElementId,
        pointer: Offset,
        previous_global_y: f32,
    ) -> Option<f32> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let line_height = node.field_layout()?.metrics().line_height;
        if !line_height.is_finite() || line_height <= 0. {
            return None;
        }
        let transform = self.render_world_transform(render);
        let inverse = transform.inverse()?;
        let pointer = inverse.transform_point(pointer);
        let previous = inverse.transform_point(Offset::new(0., previous_global_y));
        if !pointer.x.is_finite() || !pointer.y.is_finite() || !previous.y.is_finite() {
            return None;
        }
        let lines = ((pointer.y - previous.y) / line_height).trunc();
        let local = Offset::new(0., previous.y + lines * line_height);
        let global_y = transform.transform_point(local).y;
        global_y.is_finite().then_some(global_y)
    }

    /// Replaces a field's selection as a pointer gesture would: the caret
    /// blink restarts and the field repaints.
    pub fn text_field_select(
        &mut self,
        id: ElementId,
        selection: TextSelection,
        affinity: incular_text::TextAffinity,
        now: Instant,
    ) -> bool {
        let Some(render) = self.render_id(id) else {
            return false;
        };
        let Some(RenderKind::TextField(field)) =
            self.renders.get(render.0).map(|node| node.object.kind())
        else {
            return false;
        };
        let controller = field.controller.clone();
        controller.set_selection_with_affinity(selection, affinity);
        controller.reset_caret(now);
        self.mark_render_paint(render);
        true
    }

    /// The context menu of the selection area that owns a selectable label.
    #[must_use]
    pub fn selectable_text_context_menu(
        &self,
        label: ElementId,
    ) -> Option<Rc<crate::context_menu::TextContextMenuState>> {
        let area = self.selection_area_ancestor(label)?;
        match self.elements.get(area.0)?.widget.kind() {
            WidgetKind::SelectionArea { context_menu, .. } => context_menu.clone(),
            _ => None,
        }
    }

    /// Retained handle overlay attached to a selectable region, if supplied.
    #[doc(hidden)]
    pub fn selectable_region_handles_state(
        &self,
        target: ElementId,
    ) -> Option<Rc<crate::TextSelectionHandlesState>> {
        let area = self.selection_area_ancestor(target)?;
        match self.elements.get(area.0)?.widget.kind() {
            WidgetKind::SelectionArea {
                selection_handles, ..
            } => selection_handles.clone(),
            _ => None,
        }
    }

    /// Computes handle anchors from the selected fragments' shaped glyphs.
    #[doc(hidden)]
    pub fn selectable_region_handle_geometry(
        &self,
        target: ElementId,
    ) -> Option<crate::TextSelectionHandles> {
        let area = self.selection_area_ancestor(target)?;
        let selection = *self.static_selections.get(&area)?;
        let members = self.selection_paint_order.get(&area)?;
        let slice = SelectionSlice::new(self, members, selection)?;
        let mut selected = members.iter().enumerate().filter_map(|(index, member)| {
            Some((member.element, slice.range(index, member.range)?))
        });
        let first = selected.next()?;
        let last = selected.next_back().unwrap_or(first);
        let handle = |(element, range): (ElementId, TextRange), first| {
            let render = self.render_id(element)?;
            let layout = self.renders.get(render.0)?.text_layout()?;
            let (x, y, height, direction) =
                editor_selection_edge(layout.as_ref(), range.start, range.end, first)?;
            let (anchor, line_height) =
                self.text_handle_world_geometry(render, Offset::new(x, y), height)?;
            Some(crate::TextSelectionHandle {
                handle_type: match (first, direction) {
                    (true, TextDirection::Ltr) | (false, TextDirection::Rtl) => {
                        SelectionHandleType::Left
                    }
                    _ => SelectionHandleType::Right,
                },
                anchor,
                line_height,
                direction,
            })
        };
        Some(crate::TextSelectionHandles {
            start: handle(first, true)?,
            end: Some(handle(last, false)?),
        })
    }

    fn text_handle_world_geometry(
        &self,
        render: RenderObjectId,
        local: Offset,
        height: f32,
    ) -> Option<(Offset, f32)> {
        let line = Rect::from_origin_size(local - Offset::new(0., height), Size::new(0., height));
        if self.has_projective_paint_ancestor(render, true) {
            let matrix = self.render_world_paint_matrix_with_wheel_projection(render, true);
            let point = matrix.transform_point(incular_core::Point64::new(
                f64::from(local.x),
                f64::from(local.y),
            ));
            let world = Offset::new(point.x as f32, point.y as f32);
            if !(world.x.is_finite() && world.y.is_finite()) {
                return None;
            }
            let line = super::layout::project_paint_matrix_rect(matrix, line);
            return Some((world, line.size.height));
        }
        let transform = self.render_world_transform(render);
        Some((
            transform.transform_point(local),
            transform.transform_rect_bbox(line).size.height,
        ))
    }

    /// Maps the visually first handle to its retained directed edge.
    #[doc(hidden)]
    pub fn selectable_region_start_handle_moves_anchor(&self, area: ElementId) -> Option<bool> {
        let selection = *self.static_selections.get(&area)?;
        let members = self.selection_paint_order.get(&area)?;
        Some(!SelectionSlice::new(self, members, selection)?.backward)
    }

    /// Projects the moving selection edge into the magnifier without snapping
    /// the reported gesture itself. Both bounds cover the full region.
    #[doc(hidden)]
    pub fn update_selectable_region_magnifier(
        &self,
        area: ElementId,
        moves_anchor: bool,
        gesture: Offset,
    ) -> bool {
        let Some(state) = self
            .selectable_region_handles_state(area)
            .and_then(|state| state.magnifier())
        else {
            return false;
        };
        let info = (|| {
            let handles = self.selectable_region_handle_geometry(area)?;
            let first_moves_anchor = self.selectable_region_start_handle_moves_anchor(area)?;
            let handle = if first_moves_anchor == moves_anchor {
                handles.start
            } else {
                handles.end?
            };
            let (transform, size) = self.element_geometry(area)?;
            let bounds = Rect::from_origin_size(transform.transform_point(Offset::ZERO), size);
            let caret_rect = Rect::from_origin_size(
                handle.anchor - Offset::new(0., handle.line_height),
                Size::new(0., handle.line_height),
            );
            Some(crate::MagnifierInfo {
                global_gesture_position: gesture,
                current_line_boundaries: bounds,
                caret_rect,
                field_bounds: bounds,
            })
        })();
        state.set_info(info)
    }

    #[doc(hidden)]
    pub fn hide_selectable_region_magnifier(&self, area: ElementId) -> bool {
        self.selectable_region_handles_state(area)
            .and_then(|state| state.magnifier())
            .is_some_and(|state| state.set_info(None))
    }

    /// Moves exactly the captured directed endpoint. Crossing the other
    /// endpoint changes the range's direction, not the identity of the drag.
    #[doc(hidden)]
    pub fn drag_selectable_region_handle(
        &mut self,
        area: ElementId,
        moves_anchor: bool,
        point: Offset,
    ) -> Option<bool> {
        let hit = self.selectable_text_at(point);
        self.drag_selectable_region_handle_with_hit(area, moves_anchor, point, hit)
    }

    /// A scrolling handle may hit just inside the viewport while its real
    /// gesture position is outside. Keep that position for range clamping.
    #[doc(hidden)]
    pub fn drag_selectable_region_handle_with_hit(
        &mut self,
        area: ElementId,
        moves_anchor: bool,
        point: Offset,
        hit: Option<ElementId>,
    ) -> Option<bool> {
        let mut selection = *self.static_selections.get(&area)?;
        let edge = if moves_anchor {
            &mut selection.anchor
        } else {
            &mut selection.extent
        };
        let target = self.selectable_pointer_drag_target(area, edge.element, hit, point);
        let (byte, affinity, _) = self.selectable_text_affinity_at(target, point, true)?;
        let next = StaticSelectionPoint {
            element: target,
            byte,
            affinity,
        };
        let changed = *edge != next;
        if !changed && edge.affinity == next.affinity {
            return Some(false);
        }
        *edge = next;
        self.keyboard_selection_carets.remove(&area);
        self.static_selections.insert(area, selection);
        self.sync_static_selection(area);
        Some(changed)
    }

    /// The scrollable that owned the handle's initial point, independent of
    /// subsequent edge swaps and lazy child recycling.
    #[doc(hidden)]
    pub fn selectable_handle_scroll_owner(
        &self,
        area: ElementId,
        moves_anchor: bool,
        down: Offset,
    ) -> Option<ElementId> {
        let selection = self.static_selections.get(&area)?;
        let edge = if moves_anchor {
            selection.anchor
        } else {
            selection.extent
        };
        self.selection_edge_scroll_owner(edge.element, down)
            .map(|(viewport, _)| viewport)
    }

    /// Retained paragraph device pixels per logical pixel.
    #[must_use]
    pub fn paragraph_device_pixel_ratio(&self, element: ElementId) -> Option<f64> {
        let render = self.render_id(element)?;
        let RenderKind::Text {
            device_pixel_ratio, ..
        } = self.renders.get(render.0)?.object.kind()
        else {
            return None;
        };
        Some(*device_pixel_ratio)
    }

    /// Resolved locale used to shape a retained paragraph, in BCP 47 form.
    #[must_use]
    pub fn paragraph_locale(&self, id: ElementId) -> Option<&str> {
        let render = self.render_id(id)?;
        let RenderKind::Text { style, .. } = self.renders.get(render.0)?.object.kind() else {
            return None;
        };
        style.locale.as_deref()
    }

    /// Tight local selection boxes from the paragraph's retained layout.
    /// The UTF-8 range covers literal text, excluding synthetic ellipsis.
    #[must_use]
    pub fn paragraph_selection_boxes(
        &self,
        id: ElementId,
        range: TextRange,
    ) -> Option<Vec<incular_text::TextPainterBox>> {
        self.paragraph_selection_boxes_with_style(
            id,
            range,
            incular_text::BoxHeightStyle::Tight,
            incular_text::BoxWidthStyle::Tight,
        )
    }

    /// Selection boxes with caller-chosen line and run bounds.
    #[must_use]
    pub fn paragraph_selection_boxes_with_style(
        &self,
        id: ElementId,
        range: TextRange,
        height_style: incular_text::BoxHeightStyle,
        width_style: incular_text::BoxWidthStyle,
    ) -> Option<Vec<incular_text::TextPainterBox>> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let RenderKind::Text { .. } = node.object.kind() else {
            return None;
        };
        Some(
            node.text_layout()?
                .boxes_for_selection(range, height_style, width_style),
        )
    }

    /// Local caret origin and full height for a laid-out paragraph. Uses
    /// the retained glyphs and a cached template in the paragraph's style.
    #[must_use]
    pub fn paragraph_caret_metrics(
        &mut self,
        id: ElementId,
        byte: usize,
        affinity: incular_text::TextAffinity,
        caret_width: f32,
    ) -> Option<(Offset, f32)> {
        if self.has_pending_application_fonts() {
            return None;
        }
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        if node.dirty.contains(DirtyFlags::LAYOUT) {
            return None;
        }
        let layout = node.text_layout_cloned()?;
        let width = node.size.width;
        let kind = node.object.shared_kind();
        let RenderKind::Text {
            text,
            style,
            text_direction,
            height_behavior,
            strut,
            ..
        } = kind.as_ref()
        else {
            return None;
        };
        let strut = strut
            .as_deref()
            .filter(|strut| strut.font_size != Some(0.))
            .map(|strut| self.text_engine.get_mut().resolve_strut(strut, style));
        let template = self.text_engine.get_mut().layout_with_options(
            " ",
            style,
            incular_text::TextLayoutOptions::new(None, TextAlign::Start)
                .strut(strut)
                .height_behavior(*height_behavior),
        );
        let context = incular_text::ParagraphCaretContext {
            source: text,
            direction: *text_direction,
            content_width: width,
            paint_offset: Offset::ZERO,
            template_baseline: template.metrics.baseline,
            template_height: template.metrics.size.height,
            strut,
        };
        Some((
            layout.caret_offset_in_paragraph(byte, affinity, caret_width, context),
            layout.caret_height_in_paragraph(byte, affinity, context),
        ))
    }

    /// Word boundaries in the visible paragraph's original UTF-8 string,
    /// including space between words and punctuation inside a word.
    #[must_use]
    pub fn paragraph_word_boundary(&self, id: ElementId, byte: usize) -> Option<TextRange> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let RenderKind::Text { text, .. } = node.object.kind() else {
            return None;
        };
        node.text_layout()?;
        let (start, end) = incular_text::word_boundary_at(text, byte);
        Some(TextRange::new(start, end))
    }

    /// The byte offset under a view point in a selectable label.
    #[must_use]
    pub fn selectable_text_position_at(&self, id: ElementId, point: Offset) -> Option<usize> {
        self.selectable_text_affinity_position_at(id, point)
            .map(|(byte, _)| byte)
    }

    /// [`Self::selectable_text_position_at`] with the caret affinity of the
    /// hit, which decides which word a boundary offset belongs to.
    #[must_use]
    pub fn selectable_text_affinity_position_at(
        &self,
        id: ElementId,
        point: Offset,
    ) -> Option<(usize, incular_text::TextAffinity)> {
        self.selectable_text_affinity_at(id, point, false)
            .map(|(byte, affinity, _)| (byte, affinity))
    }

    fn selectable_text_affinity_at(
        &self,
        id: ElementId,
        point: Offset,
        snap_drag: bool,
    ) -> Option<(usize, incular_text::TextAffinity, bool)> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let layout = node.text_layout()?;
        let mut local = self.text_local_pointer_position(render, point, Some(point))?;
        let mut inside = true;
        if snap_drag {
            let direction = match node.object.kind() {
                RenderKind::Text { text_direction, .. } => *text_direction,
                // The standalone label shapes in automatic direction. Its
                // first logical cluster supplies the resolved leading side.
                RenderKind::SelectableText { .. }
                    if layout
                        .lines
                        .first()
                        .and_then(|line| line.clusters.iter().min_by_key(|cluster| cluster.start))
                        .is_some_and(|cluster| cluster.is_rtl()) =>
                {
                    TextDirection::Rtl
                }
                _ => TextDirection::Ltr,
            };
            let rect = Rect::from_origin_size(Offset::ZERO, node.size);
            inside = SelectionUtils::get_result_based_on_rect(rect, local) == SelectionResult::End;
            if !inside {
                local = SelectionUtils::adjust_drag_offset(rect, local, direction);
            }
        }
        let position = layout.closest_text_position(local);
        Some((position.offset, position.affinity, inside))
    }

    /// The context menu state of a field built with a context menu builder.
    #[must_use]
    pub fn text_field_context_menu(
        &self,
        id: ElementId,
    ) -> Option<Rc<crate::context_menu::TextContextMenuState>> {
        self.elements
            .get(id.0)
            .and_then(|element| match element.widget.kind() {
                WidgetKind::TextField(spec) if spec.has_context_menu_builder => {
                    spec.context_menu.clone()
                }
                _ => None,
            })
    }
    /// Whether an editor uses legacy selection controls and its explicit toolbar flags.
    #[doc(hidden)]
    pub fn text_field_toolbar_policy(
        &self,
        id: ElementId,
    ) -> Option<(bool, Option<crate::ToolbarOptions>)> {
        match self.elements.get(id.0)?.widget.kind() {
            WidgetKind::TextField(spec) => {
                Some((spec.legacy_selection_controls, spec.toolbar_options))
            }
            _ => None,
        }
    }

    /// Whether this editor has a custom magnifier to present.
    #[doc(hidden)]
    pub fn text_field_has_magnifier(&self, id: ElementId) -> bool {
        self.text_field_magnifier(id).is_some()
    }

    fn text_field_magnifier(&self, id: ElementId) -> Option<&crate::magnifier::TextMagnifierState> {
        match self.elements.get(id.0)?.widget.kind() {
            WidgetKind::TextField(spec) => spec.text_magnifier.as_deref(),
            _ => None,
        }
    }

    /// Project the caret, line and field to the owning overlay's view.
    /// The gesture point and the line-snapped text hit can differ.
    #[doc(hidden)]
    pub fn update_text_field_magnifier(
        &self,
        id: ElementId,
        gesture: Offset,
        text_hit: Offset,
    ) -> bool {
        let Some(state) = self.text_field_magnifier(id) else {
            return false;
        };
        let info = (|| {
            let (position, affinity) = self.text_field_position_at(id, text_hit)?;
            let render = self.render_id(id)?;
            let node = self.renders.get(render.0)?;
            let RenderKind::TextField(field) = node.object.kind() else {
                return None;
            };
            let layout = node.field_layout()?;
            let (start, end) = field.controller.with_value(|value| {
                (
                    line_boundary(&layout, &value.text, position, affinity, false, false),
                    line_boundary(&layout, &value.text, position, affinity, true, false),
                )
            });
            let start = self.editable_local_caret_rect(
                id,
                start?.0,
                incular_text::TextAffinity::Downstream,
            )?;
            let end =
                self.editable_local_caret_rect(id, end?.0, incular_text::TextAffinity::Upstream)?;
            let caret = self.editable_local_caret_rect(id, position, affinity)?;
            let left = start.origin.x + start.size.width * 0.5;
            let right = end.origin.x + end.size.width * 0.5;
            let bottom = end.origin.y + end.size.height;
            let line = Rect::from_origin_size(
                Offset::new(left.min(right), start.origin.y.min(bottom)),
                Size::maybe_new((right - left).abs(), (bottom - start.origin.y).abs())?,
            );
            let world = self.render_world_transform(render);
            let field_bounds = Rect::from_origin_size(Offset::ZERO, node.size);
            Some(crate::MagnifierInfo {
                global_gesture_position: gesture,
                current_line_boundaries: world.try_transform_rect_bbox(line)?,
                caret_rect: world.try_transform_rect_bbox(caret)?,
                field_bounds: world.try_transform_rect_bbox(field_bounds)?,
            })
        })();
        state.set_info(info)
    }

    /// Removes any magnifier without detaching the editor or its handles.
    #[doc(hidden)]
    pub fn hide_text_field_magnifier(&self, id: ElementId) -> bool {
        self.text_field_magnifier(id)
            .is_some_and(|state| state.set_info(None))
    }

    /// Invokes the current callback on a tap, returning false when the
    /// application has not supplied one.
    #[doc(hidden)]
    pub fn dispatch_text_selection_handle_tap(
        &self,
        field: ElementId,
        mut report: impl FnMut(TextEditingCallbackError),
    ) -> bool {
        let Some(callback) = self.elements.get(field.0).and_then(|element| {
            let WidgetKind::TextField(spec) = element.widget.kind() else {
                return None;
            };
            spec.on_selection_handle_tapped.clone()
        }) else {
            return false;
        };
        run_editing_callback(
            TextEditingCallback::SelectionHandleTapped,
            || callback(),
            &mut report,
        );
        true
    }

    /// The shared toolbar overlay, including a currently open suggestions menu.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_toolbar_state(
        &self,
        id: ElementId,
    ) -> Option<Rc<crate::context_menu::TextContextMenuState>> {
        match self.elements.get(id.0)?.widget.kind() {
            WidgetKind::TextField(spec) => spec.context_menu.clone(),
            _ => None,
        }
    }

    pub(super) fn text_field_spell_check_menu_visible(&self, id: ElementId) -> bool {
        self.elements.get(id.0).is_some_and(|element| {
            let WidgetKind::TextField(spec) = element.widget.kind() else {
                return false;
            };
            spec.context_menu
                .as_ref()
                .is_some_and(|menu| menu.is_spell_check_showing())
        })
    }

    /// The overlay to which an enabled spell checker can present suggestions.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_spell_check_toolbar(
        &self,
        id: ElementId,
    ) -> Option<Rc<crate::context_menu::TextContextMenuState>> {
        let element = self.elements.get(id.0)?;
        element.editor_state()?.spell_check_session.as_ref()?;
        match element.widget.kind() {
            WidgetKind::TextField(spec) if spec.allows_spell_check_toolbar() => {
                spec.context_menu.clone()
            }
            _ => None,
        }
    }

    /// Whether the current suggestions toolbar offers a deletion action.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_offers_suggestion_delete(&self, id: ElementId) -> bool {
        matches!(
            self.elements.get(id.0).map(|element| element.widget.kind()),
            Some(WidgetKind::TextField(spec)) if spec.spell_check.as_ref().is_some_and(
                crate::SpellCheckConfiguration::offers_suggestion_delete_action,
            )
        )
    }

    /// The configured selection behavior of a suggestion button.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_collapses_suggestion_selection(&self, id: ElementId) -> bool {
        match self.elements.get(id.0).map(|element| element.widget.kind()) {
            Some(WidgetKind::TextField(spec)) => spec
                .spell_check
                .as_ref()
                .is_some_and(crate::SpellCheckConfiguration::collapses_suggestion_selection),
            _ => false,
        }
    }

    /// Returns the selectable label under `point`, if it belongs to a selection area.
    #[must_use]
    pub fn selectable_text_at(&self, point: Offset) -> Option<ElementId> {
        let hit = self
            .hit_test(point)
            .and_then(|render| self.element_for_render(render))?;
        self.selectable_text_ancestor(hit)
    }
    /// [`Self::selectable_text_at`] for a hit test the caller already ran.
    #[must_use]
    pub fn selectable_text_for_hit(&self, hit: &PointerHitTest) -> Option<ElementId> {
        let hit = hit
            .target()
            .and_then(|render| self.element_for_render(render))?;
        self.selectable_text_ancestor(hit)
    }
    /// Starts a mouse selection from a translucent region's empty space.
    /// This does not loosen the ordinary half-open hit boxes for text or
    /// accept a region that was not on the pointer path.
    #[doc(hidden)]
    pub fn selectable_region_pointer_start(
        &self,
        hit: &PointerHitTest,
        point: Offset,
    ) -> Option<ElementId> {
        if hit.target().is_some() {
            return None;
        }
        let area = hit.raw().iter().copied().find(|element| {
            self.elements.get(element.0).is_some_and(|entry| {
                matches!(entry.widget.kind(), WidgetKind::SelectionArea { .. })
            })
        })?;
        let (entries, _) = self.selection_command_members(area, true, true);
        // Rank in the same view coordinates as the pointer. Inverse
        // transforms can move an exact right or bottom corner a few ULPs
        // either way, which is enough to pick the preceding inline child.
        entries
            .into_iter()
            .filter_map(|member| {
                let bounds = self.element_bounds(member.element)?;
                let left = bounds.origin.x;
                let top = bounds.origin.y;
                let right = left + bounds.size.width;
                let bottom = top + bounds.size.height;
                let dx = (left - point.x).max(point.x - right).max(0.);
                let dy = (top - point.y).max(point.y - bottom).max(0.);
                let distance = dx.hypot(dy);
                Some((member.element, distance))
            })
            // At a shared bottom/top edge, the following member owns the
            // edge. Reverse ties, but keep the nearest independent of order.
            .rev()
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(element, _)| element)
    }

    /// An empty part of a scrollable can start a long-press selection.
    /// Resolve to the closest visible member of that same viewport/region,
    /// but keep the actual down position for scroll ownership.
    #[doc(hidden)]
    pub fn selectable_padding_long_press(
        &self,
        hit: &PointerHitTest,
        point: Offset,
    ) -> Option<(ElementId, Offset)> {
        let hit = self.element_for_render(hit.target()?)?;
        let (viewport, _, _, _, _) = self.scrollable_viewport_chain(hit).into_iter().next()?;
        let (boundary, policy) = std::iter::successors(Some(viewport), |&id| self.parent(id))
            .find_map(|id| {
                self.selection_boundary_policy(id)
                    .map(|policy| (id, policy))
            })?;
        if !policy.accepts_children() {
            return None;
        }
        let area = self.selection_command_owner(boundary);
        let viewport_bounds = self.element_bounds(viewport)?;
        if !viewport_bounds.contains(point) {
            return None;
        }
        self.selectable_texts_in_area(area)
            .into_iter()
            .filter_map(|member| {
                if !self.is_ancestor(viewport, member.element) {
                    return None;
                }
                let bounds = self
                    .element_bounds(member.element)?
                    .intersection(viewport_bounds)?;
                if bounds.size.width <= 0. || bounds.size.height <= 0. {
                    return None;
                }
                let dx = (bounds.size.width * 0.5).min(0.5);
                let dy = (bounds.size.height * 0.5).min(0.5);
                let probe = Offset::new(
                    point.x.clamp(
                        bounds.origin.x + dx,
                        bounds.origin.x + bounds.size.width - dx,
                    ),
                    point.y.clamp(
                        bounds.origin.y + dy,
                        bounds.origin.y + bounds.size.height - dy,
                    ),
                );
                let distance = (probe.x - point.x).hypot(probe.y - point.y);
                Some((member.element, probe, distance))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(label, probe, _)| (label, probe))
    }

    #[must_use]
    pub fn is_selectable_text(&self, id: ElementId) -> bool {
        self.is_selection_label(id)
    }
    /// Whether `id` is a selectable label: a `SelectableText`, or a plain
    /// `Text` whose nearest selection boundary accepts children. Flutter's
    /// `Text` registers its paragraph with `SelectionContainer.maybeOf`, so
    /// text under a `SelectionArea` is selectable while text under
    /// `SelectionContainer.disabled` or outside any area is not.
    #[must_use]
    pub fn is_selection_label(&self, id: ElementId) -> bool {
        let Some(entry) = self.elements.get(id.0) else {
            return false;
        };
        match entry.widget.kind() {
            WidgetKind::SelectableText { .. } => true,
            WidgetKind::Text { text, .. }
                if !text.is_empty() && !owns_only_inline_selection_children(&entry.widget) =>
            {
                let mut current = id;
                while let Some(parent) = self.parent(current) {
                    if let Some(policy) = self.selection_boundary_policy(parent) {
                        return policy.accepts_children();
                    }
                    current = parent;
                }
                false
            }
            _ => false,
        }
    }
    /// Extends a captured read-only drag even when the cursor is between
    /// labels or outside their bounds. A different region never takes over.
    #[doc(hidden)]
    pub fn selectable_text_extend_pointer_drag(
        &mut self,
        current: ElementId,
        hit: Option<ElementId>,
        point: Offset,
    ) -> Option<ElementId> {
        let area = self.selection_area_ancestor(current)?;
        let target = self.selectable_pointer_drag_target(area, current, hit, point);
        let target = self
            .selectable_inline_drag_edge(area, target, point)
            .unwrap_or(target);
        self.selectable_text_set_selection(target, point, true)
            .then_some(target)
    }

    /// A point at the painted edge of a mixed paragraph may hit the outer
    /// render box even though its first or last *selectable* is an inline
    /// child. Use that child at the outer boundary before clamping to the
    /// nearest literal fragment, which would otherwise omit its text.
    fn selectable_inline_drag_edge(
        &self,
        area: ElementId,
        target: ElementId,
        point: Offset,
    ) -> Option<ElementId> {
        let element = self.elements.get(target.0)?;
        let WidgetKind::Text {
            text,
            inline: Some(_),
            ..
        } = element.widget.kind()
        else {
            return None;
        };
        if !text.starts_with('\u{fffc}') && !text.ends_with('\u{fffc}') {
            return None;
        }
        let byte = self.selectable_text_affinity_at(target, point, true)?.0;
        let members = self.selection_paint_order.get(&area)?;
        let mut literal = members.iter().filter(|member| member.element == target);
        let first = literal.next()?;
        let last = literal.next_back().unwrap_or(first);
        let belongs_to_target = |member: &&SelectionMember| {
            member.element == target || self.is_ancestor(target, member.element)
        };
        let member = if byte < first.range.start {
            members.iter().find(belongs_to_target)
        } else if byte > last.range.end {
            members.iter().rfind(belongs_to_target)
        } else {
            None
        }?;
        (member.element != target).then_some(member.element)
    }

    /// Extends a long-press drag from the original selected word while
    /// retaining the active edge's position among this region's labels.
    #[doc(hidden)]
    pub fn selectable_text_extend_word_drag(
        &mut self,
        anchor: ElementId,
        anchor_word: TextSelection,
        hit: Option<ElementId>,
        point: Offset,
    ) -> Option<ElementId> {
        self.selectable_text_extend_unit_drag(anchor, anchor_word, hit, point, false)
    }

    /// Moves only the extent of a range that survived a held word request.
    /// Its existing anchor may belong to a different paragraph.
    #[doc(hidden)]
    pub fn selectable_text_extend_held_range(
        &mut self,
        label: ElementId,
        hit: Option<ElementId>,
        point: Offset,
    ) -> Option<ElementId> {
        let area = self.selection_area_ancestor(label)?;
        let selection = *self.static_selections.get(&area)?;
        let target =
            self.selectable_pointer_drag_target(area, selection.extent.element, hit, point);
        let (byte, affinity, inside) = self.selectable_text_affinity_at(target, point, true)?;
        let entries = self.selectable_texts_in_area(area);
        let target_index = selection_member_index(
            &entries,
            StaticSelectionPoint {
                element: target,
                byte,
                affinity,
            },
        )?;
        let anchor_index = selection_member_index(&entries, selection.anchor)?;
        let fragment = entries[target_index].range;
        let (extent, affinity) = if inside {
            let (start, end) =
                incular_text::word_boundary_at(self.selectable_text_value(target)?, byte);
            if (target_index, byte) < (anchor_index, selection.anchor.byte) {
                (start, TextAffinity::Downstream)
            } else {
                (end, TextAffinity::Upstream)
            }
        } else {
            (byte, affinity)
        };
        self.static_selections.insert(
            area,
            StaticSelection {
                extent: StaticSelectionPoint {
                    element: target,
                    byte: extent.clamp(fragment.start, fragment.end),
                    affinity,
                },
                ..selection
            },
        );
        self.sync_static_selection(area);
        Some(target)
    }

    /// Extends a triple-click drag with whole logical paragraphs.
    #[doc(hidden)]
    pub fn selectable_text_extend_paragraph_drag(
        &mut self,
        anchor: ElementId,
        anchor_paragraph: TextSelection,
        hit: Option<ElementId>,
        point: Offset,
    ) -> Option<ElementId> {
        self.selectable_text_extend_unit_drag(anchor, anchor_paragraph, hit, point, true)
    }

    fn selectable_text_extend_unit_drag(
        &mut self,
        anchor: ElementId,
        anchor_unit: TextSelection,
        hit: Option<ElementId>,
        point: Offset,
        paragraph: bool,
    ) -> Option<ElementId> {
        let area = self.selection_area_ancestor(anchor)?;
        let current = self
            .static_selections
            .get(&area)
            .map_or(anchor, |selection| selection.extent.element);
        let target = self.selectable_pointer_drag_target(area, current, hit, point);
        self.selectable_text_select_units_to(anchor, anchor_unit, target, point, paragraph)
            .then_some(target)
    }

    /// The actual region owning keyboard selection, excluding standalone
    /// read-only editors and delegates without a SelectionArea.
    #[doc(hidden)]
    pub fn selectable_keyboard_region(&self, target: ElementId) -> Option<ElementId> {
        if matches!(
            self.elements.get(target.0)?.widget.kind(),
            WidgetKind::SelectableText { .. }
        ) {
            return None;
        }
        let area = self.selection_area_ancestor(target)?;
        matches!(
            self.elements.get(area.0)?.widget.kind(),
            WidgetKind::SelectionArea { .. }
        )
        .then_some(area)
    }

    fn custom_selection_keyboard(
        &self,
        target: ElementId,
    ) -> Option<(
        ElementId,
        &crate::selection_surface::CustomSelectionKeyboard,
    )> {
        let mut element = Some(target);
        while let Some(id) = element {
            let node = self.elements.get(id.0)?;
            if let Some(surface) = node.widget.environment_value() {
                return Some((id, surface));
            }
            if matches!(node.widget.kind(), WidgetKind::SelectionArea { .. }) {
                // A nested ordinary region owns its own keyboard actions.
                return None;
            }
            element = node.parent;
        }
        None
    }

    /// What `pick` takes from the nearest [`CopyScope`](crate::CopyScope)
    /// around `target` that has it, unless a selectable region comes first.
    fn find_in_copy_scope<T>(
        &self,
        target: ElementId,
        pick: impl Fn(&crate::copy_scope::CopyCallbacks) -> Option<T>,
    ) -> Option<T> {
        let mut element = Some(target);
        while let Some(id) = element {
            let node = self.elements.get(id.0)?;
            if let Some(picked) = node.widget.environment_value().and_then(&pick) {
                return Some(picked);
            }
            if matches!(node.widget.kind(), WidgetKind::SelectionArea { .. })
                || node
                    .widget
                    .environment_value::<crate::selection_surface::CustomSelectionKeyboard>()
                    .is_some()
            {
                return None;
            }
            element = node.parent;
        }
        None
    }

    /// Dispatches Select All to the custom selectable containing focus.
    #[doc(hidden)]
    pub fn select_all_in_custom_surface(&self, target: ElementId) -> bool {
        if let Some(select_all) = self.find_in_copy_scope(target, |scope| scope.select_all.clone())
        {
            select_all();
            return true;
        }
        let Some((_, surface)) = self.custom_selection_keyboard(target) else {
            return false;
        };
        surface.select_all();
        true
    }

    /// The outer option denotes a focused custom selectable. The inner one
    /// is its live payload, which may be absent without ignoring Copy.
    #[doc(hidden)]
    pub fn copy_from_custom_surface(&self, target: ElementId) -> Option<Option<String>> {
        if let Some(copy) = self.find_in_copy_scope(target, |scope| Some(scope.copy.clone())) {
            return Some(copy());
        }
        self.custom_selection_keyboard(target).map(|(_, surface)| {
            surface
                .selected_content()
                .map(|selected| selected.plain_text)
        })
    }

    /// A plain caret movement is consumed by the custom selection boundary
    /// without collapsing its selection; only extending commands move an edge.
    #[doc(hidden)]
    pub fn extend_selection_in_custom_surface(
        &self,
        target: ElementId,
        forward: bool,
        collapse: bool,
        granularity: Option<crate::TextGranularity>,
    ) -> bool {
        let Some((owner, surface)) = self.custom_selection_keyboard(target) else {
            return false;
        };
        if !collapse {
            if let Some(unit) = granularity {
                surface.extend(forward, unit);
            } else if let Ok(transform) = self.element_paint_matrix_to(owner, None) {
                surface.extend_vertically(forward, transform);
            }
        }
        true
    }

    /// Extends one selection edge across the region's ordered fragments.
    /// Returns the edge used, so successive keys keep the same edge after
    /// a reversal. A document move can traverse all remaining fragments.
    #[doc(hidden)]
    pub fn extend_selectable_region_granularly(
        &mut self,
        area: ElementId,
        forward: bool,
        adjusting_extent: Option<bool>,
        granularity: crate::TextGranularity,
    ) -> Option<bool> {
        let mut selection = *self.static_selections.get(&area)?;
        let members = self.selection_paint_order.get(&area)?;
        let adjusting_extent = adjusting_extent.unwrap_or_else(|| {
            self.selectable_edge_matching_direction(area, members, selection, forward)
        });
        let edge = if adjusting_extent {
            &mut selection.extent
        } else {
            &mut selection.anchor
        };
        let mut position = *edge;
        let mut index = selection_member_index(members, position)?;
        let mut touched = Vec::new();
        loop {
            let member = members[index];
            let (byte, affinity, result) =
                self.extend_paragraph_granularly(position, member.range, forward, granularity)?;
            *edge = StaticSelectionPoint {
                element: member.element,
                byte,
                affinity,
            };
            touched.push(*edge);
            let adjacent = match result {
                SelectionResult::Next if forward => index.checked_add(1),
                SelectionResult::Previous if !forward => index.checked_sub(1),
                _ => None,
            };
            let Some((next_index, next)) =
                adjacent.and_then(|index| members.get(index).map(|next| (index, next)))
            else {
                break;
            };
            index = next_index;
            position = StaticSelectionPoint {
                element: next.element,
                byte: if forward {
                    next.range.start
                } else {
                    next.range.end
                },
                affinity: if forward {
                    TextAffinity::Downstream
                } else {
                    TextAffinity::Upstream
                },
            };
        }
        self.record_keyboard_selection_carets(area, selection, touched);
        self.static_selections.insert(area, selection);
        self.sync_static_selection(area);
        Some(adjusting_extent)
    }

    /// Extends by visual lines. The retained column is local to the
    /// selection region, so later keys follow its current paint placement.
    #[doc(hidden)]
    pub fn extend_selectable_region_directionally(
        &mut self,
        area: ElementId,
        forward: bool,
        adjusting_extent: Option<bool>,
        local_x: Option<f32>,
    ) -> Option<(bool, f32)> {
        use crate::SelectionExtendDirection::{Backward, Forward, NextLine, PreviousLine};

        let mut selection = *self.static_selections.get(&area)?;
        let members = self.selection_paint_order.get(&area)?;
        let adjusting_extent = adjusting_extent.unwrap_or_else(|| {
            self.selectable_edge_matching_direction(area, members, selection, forward)
        });
        let old_edge = if adjusting_extent {
            selection.extent
        } else {
            selection.anchor
        };
        let local_x = if let Some(x) = local_x {
            x
        } else {
            self.selection_point(
                area,
                members,
                selection,
                old_edge,
                SelectionHandleType::Collapsed,
            )?
            .local_position
            .x
        };
        let render = self.render_id(area)?;
        let global_x = self
            .render_world_paint_matrix_with_wheel_projection(render, true)
            .transform_point(incular_core::Point64::new(f64::from(local_x), 0.))
            .x as f32;
        if !global_x.is_finite() {
            return None;
        }
        let edge = if adjusting_extent {
            &mut selection.extent
        } else {
            &mut selection.anchor
        };
        let index = selection_member_index(members, old_edge)?;
        let (byte, affinity, result) = self.extend_paragraph_directionally(
            old_edge,
            members[index].range,
            if forward { NextLine } else { PreviousLine },
            global_x,
        )?;
        *edge = StaticSelectionPoint {
            byte,
            affinity,
            ..old_edge
        };
        let mut touched = vec![*edge];
        let adjacent = match result {
            SelectionResult::Next if forward => index.checked_add(1),
            SelectionResult::Previous if !forward => index.checked_sub(1),
            _ => None,
        };
        if let Some(next) = adjacent.and_then(|index| members.get(index)) {
            let position = StaticSelectionPoint {
                element: next.element,
                byte: if forward {
                    next.range.start
                } else {
                    next.range.end
                },
                affinity: if forward {
                    TextAffinity::Downstream
                } else {
                    TextAffinity::Upstream
                },
            };
            let (byte, affinity, _) = self.extend_paragraph_directionally(
                position,
                next.range,
                if forward { Forward } else { Backward },
                global_x,
            )?;
            *edge = StaticSelectionPoint {
                byte,
                affinity,
                ..position
            };
            touched.push(*edge);
        }
        self.record_keyboard_selection_carets(area, selection, touched);
        self.static_selections.insert(area, selection);
        self.sync_static_selection(area);
        Some((adjusting_extent, local_x))
    }

    /// Reveals just the keyboard-adjusted edge. The horizontal request is
    /// the text hit position, not a wider painted caret; vertically the
    /// whole selected line must fit. A range spanning into a scrollable
    /// from outside should not unexpectedly drive that inner viewport.
    #[doc(hidden)]
    pub fn reveal_selectable_keyboard_edge(&self, area: ElementId, adjusting_extent: bool) -> bool {
        let Some(selection) = self.static_selections.get(&area) else {
            return false;
        };
        let (edge, opposite) = if adjusting_extent {
            (selection.extent, selection.anchor)
        } else {
            (selection.anchor, selection.extent)
        };
        let Some(render) = self.render_id(edge.element) else {
            return false;
        };
        let Some(layout) = self.renders.get(render.0).and_then(RenderNode::text_layout) else {
            return false;
        };
        let line_index = line_for_caret(layout.as_ref(), edge.byte, edge.affinity);
        let Some(line) = layout.get_line(line_index) else {
            return false;
        };
        let x = line_caret_x_for_affinity(layout.as_ref(), line_index, edge.byte, edge.affinity);
        let transform = self.render_world_transform(render);
        let Some((viewport, controller, axis, reverse, _)) = self
            .scrollable_viewport_chain(edge.element)
            .into_iter()
            .find(|(viewport, ..)| self.is_ancestor(*viewport, opposite.element))
        else {
            return false;
        };
        let Some((placement, viewport_size)) = self.element_geometry(viewport) else {
            return false;
        };
        let Some(inverse) = placement.inverse() else {
            return false;
        };
        if !viewport_size.width.is_finite()
            || !viewport_size.height.is_finite()
            || viewport_size.width <= 0.
            || viewport_size.height <= 0.
        {
            return false;
        }
        let into_viewport = inverse.then(transform);
        let top = into_viewport.transform_point(Offset::new(x, line.top()));
        let bottom = into_viewport.transform_point(Offset::new(x, line.top() + line.height()));
        if ![top.x, top.y, bottom.x, bottom.y]
            .into_iter()
            .all(f32::is_finite)
        {
            return false;
        }
        let excess = match axis {
            Axis::Horizontal => top.x - top.x.clamp(0., viewport_size.width),
            Axis::Vertical => {
                let first = top.y.min(bottom.y);
                let last = top.y.max(bottom.y);
                if first <= 0. && last >= viewport_size.height {
                    0.
                } else if last > viewport_size.height {
                    last - viewport_size.height
                } else {
                    first.min(0.)
                }
            }
        };
        let pixels = controller.offset();
        let next = (pixels + if reverse { -excess } else { excess })
            .clamp(controller.min_offset(), controller.max_offset());
        next != pixels && controller.jump_to_position(next)
    }

    fn selectable_edge_matching_direction(
        &self,
        area: ElementId,
        members: &[SelectionMember],
        selection: StaticSelection,
        forward: bool,
    ) -> bool {
        let locate = |point| {
            self.selection_point(
                area,
                members,
                selection,
                point,
                SelectionHandleType::Collapsed,
            )
            .map(|point| point.local_position)
        };
        let reversed = locate(selection.anchor)
            .zip(locate(selection.extent))
            .is_some_and(|(start, end)| start.y > end.y || (start.y == end.y && start.x > end.x));
        forward != reversed
    }

    fn record_keyboard_selection_carets(
        &mut self,
        area: ElementId,
        selection: StaticSelection,
        touched: Vec<StaticSelectionPoint>,
    ) {
        let previous = self.keyboard_selection_carets.remove(&area);
        let Some(members) = self.selection_paint_order.get(&area) else {
            return;
        };
        let Some(slice) = SelectionSlice::new(self, members, selection) else {
            return;
        };
        // A visited fragment whose range is now empty retains its endpoint
        // for the render-paragraph selection API, without painting a box.
        let mut collapsed = previous.map_or_else(Vec::new, |state| state.collapsed);
        collapsed.extend(touched);
        let mut retained_fragments = FastHashSet::default();
        // Latest visit wins if a command returned to the same fragment.
        collapsed.reverse();
        collapsed.retain(|&point| {
            selection_member_index(members, point).is_some_and(|index| {
                slice.range(index, members[index].range).is_none()
                    && retained_fragments.insert(index)
            })
        });
        if !collapsed.is_empty() {
            self.keyboard_selection_carets.insert(
                area,
                KeyboardSelectionCarets {
                    selection,
                    collapsed,
                },
            );
        }
    }

    /// The boundary used for consecutive clicks across selectable labels.
    #[doc(hidden)]
    pub fn selectable_text_region(&self, id: ElementId) -> Option<ElementId> {
        self.selection_area_ancestor(id)
    }

    #[doc(hidden)]
    pub fn selectable_region_status_notifier(
        &self,
        label: ElementId,
    ) -> Option<crate::SelectableRegionSelectionStatusNotifier> {
        let area = self.selection_area_ancestor(label)?;
        self.selection_area_controller(area)
            .map(|controller| controller.selection_status_notifier())
    }

    fn selectable_pointer_drag_target(
        &self,
        area: ElementId,
        current: ElementId,
        hit: Option<ElementId>,
        point: Offset,
    ) -> ElementId {
        hit.filter(|&hit| hit == current || self.selection_area_ancestor(hit) == Some(area))
            .or_else(|| self.selectable_outside_drag_target(area, current, point))
            .unwrap_or(current)
    }

    fn selectable_outside_drag_target(
        &self,
        area: ElementId,
        current: ElementId,
        point: Offset,
    ) -> Option<ElementId> {
        let entries = self.selectable_texts_in_area(area);
        let mut index = self
            .static_selections
            .get(&area)
            .and_then(|selection| selection_member_index(&entries, selection.extent))
            .filter(|&index| entries[index].element == current)
            .or_else(|| entries.iter().position(|entry| entry.element == current))?;
        let mut last = None;
        loop {
            let render = self.render_id(entries[index].element)?;
            let node = self.renders.get(render.0)?;
            let local = self
                .render_world_transform(render)
                .inverse_transform_point(point)?;
            let rect = Rect::from_origin_size(Offset::ZERO, node.size);
            let next = match SelectionUtils::get_result_based_on_rect(rect, local) {
                SelectionResult::Next if index + 1 < entries.len() => index + 1,
                SelectionResult::Previous if index > 0 => index - 1,
                _ => return Some(entries[index].element),
            };
            // Between adjacent labels, keep the edge on the label we
            // approached from rather than bouncing between their bounds.
            if last == Some(next) {
                return Some(entries[next].element);
            }
            last = Some(index);
            index = next;
        }
    }

    /// Starts or extends read-only selection from a pointer position. The
    /// caret index is recovered from the cached Parley-backed layout; changing
    /// selection therefore never reshapes or rasterizes the text.
    pub fn selectable_text_set_selection(
        &mut self,
        id: ElementId,
        point: Offset,
        extend: bool,
    ) -> bool {
        let Some(area) = self.selection_area_ancestor(id) else {
            return false;
        };
        self.keyboard_selection_carets.remove(&area);
        // Use shaped line positions and caret stops. A single nominal
        // line height cannot locate a hit between differently sized runs.
        let Some((byte, affinity, _)) = self.selectable_text_affinity_at(id, point, extend) else {
            return false;
        };
        let point = StaticSelectionPoint {
            element: id,
            byte,
            affinity,
        };
        if extend
            && self
                .static_selections
                .get(&area)
                .is_some_and(|selection| selection.area != area)
        {
            return false;
        }
        let anchor = if extend {
            self.static_selections
                .get(&area)
                .copied()
                .map(|selection| selection.anchor)
                .unwrap_or(point)
        } else {
            point
        };
        self.static_selections.insert(
            area,
            StaticSelection {
                area,
                anchor,
                extent: point,
            },
        );
        self.sync_static_selection(area);
        true
    }
    /// Selects the word hit by a registered paragraph's view-space point.
    /// At a word boundary an upstream caret belongs to the preceding word.
    pub fn selectable_text_select_word_at(
        &mut self,
        id: ElementId,
        point: Offset,
    ) -> Option<TextSelection> {
        let selection = self.selectable_text_word_at(id, point)?;
        self.selectable_text_select(id, selection)
            .then_some(selection)
    }

    /// Reports whether the local caret hit belongs to an active, noncollapsed
    /// paragraph selection, including when other paragraphs own its endpoints.
    #[doc(hidden)]
    pub fn selectable_text_hit_is_selected(&self, id: ElementId, point: Offset) -> bool {
        let Some((byte, affinity)) = self.selectable_text_affinity_position_at(id, point) else {
            return false;
        };
        self.paragraph_selection_contains_position(id, byte, affinity)
    }

    pub(super) fn paragraph_selection_contains_position(
        &self,
        id: ElementId,
        byte: usize,
        affinity: TextAffinity,
    ) -> bool {
        self.retained_paragraph_selections(id)
            .into_iter()
            .any(|selection| {
                !selection.is_collapsed()
                    && (selection.start() < byte
                        || (selection.start() == byte && affinity == TextAffinity::Downstream))
                    && (byte < selection.end()
                        || (byte == selection.end() && affinity == TextAffinity::Upstream))
            })
    }

    /// Tests the view-space bounds of a region's current visual selection.
    #[doc(hidden)]
    pub fn selectable_region_selection_contains(&self, label: ElementId, point: Offset) -> bool {
        let Some(area) = self.selection_area_ancestor(label) else {
            return false;
        };
        let Some(controller) = self.selection_area_controller(area) else {
            return false;
        };
        let Some(render) = self.render_id(area) else {
            return false;
        };
        let transform = self.render_world_transform(render);
        controller
            .selection_geometry()
            .selection_rects
            .into_iter()
            .any(|rect| {
                let bounds = transform.transform_rect_bbox(rect);
                point.x >= bounds.origin.x
                    && point.x < bounds.origin.x + bounds.size.width
                    && point.y >= bounds.origin.y
                    && point.y < bounds.origin.y + bounds.size.height
            })
    }

    pub(super) fn selectable_text_word_at(
        &self,
        id: ElementId,
        point: Offset,
    ) -> Option<TextSelection> {
        let (byte, affinity) = self.selectable_text_affinity_position_at(id, point)?;
        let text = self.selectable_text_value(id)?;
        let probe = match affinity {
            incular_text::TextAffinity::Upstream => text
                .get(..byte)?
                .char_indices()
                .next_back()
                .map_or(0, |(index, _)| index),
            incular_text::TextAffinity::Downstream => byte,
        };
        let (start, end) = incular_text::word_boundary_at(text, probe);
        Some(TextSelection::new(start, end))
    }

    pub(super) fn selectable_text_paragraph_at(
        &self,
        id: ElementId,
        point: Offset,
    ) -> Option<TextSelection> {
        let (byte, affinity) = self.selectable_text_affinity_position_at(id, point)?;
        let text = self.selectable_text_value(id)?;
        let (start, end) = selectable_paragraph_boundary(text, byte, affinity);
        Some(if byte > end {
            TextSelection::collapsed(byte)
        } else {
            TextSelection::new(start, end)
        })
    }

    /// Selects a logical paragraph, including its terminating line break.
    #[doc(hidden)]
    pub fn selectable_text_select_paragraph_at(
        &mut self,
        id: ElementId,
        point: Offset,
    ) -> Option<TextSelection> {
        let selection = self.selectable_text_paragraph_at(id, point)?;
        self.selectable_text_select(id, selection)
            .then_some(selection)
    }

    /// Extends a static selection from a fixed anchor word to the word under
    /// `point` in `id` (`SelectableRegionState._selectEndTo` with
    /// `TextGranularity.word`). The anchor word stays whole whichever way the
    /// drag goes; the extent snaps to the word start when the drag moves
    /// backwards and to the word end when it moves forwards.
    pub fn selectable_text_select_words_to(
        &mut self,
        anchor: ElementId,
        anchor_word: TextSelection,
        id: ElementId,
        point: Offset,
    ) -> bool {
        self.selectable_text_select_units_to(anchor, anchor_word, id, point, false)
    }

    fn selectable_text_select_units_to(
        &mut self,
        anchor: ElementId,
        anchor_unit: TextSelection,
        id: ElementId,
        point: Offset,
        paragraph: bool,
    ) -> bool {
        let Some(area) = self.selection_area_ancestor(id) else {
            return false;
        };
        if self.selection_area_ancestor(anchor) != Some(area) {
            return false;
        }
        let Some(text) = self.selectable_text_value(id) else {
            return false;
        };
        let Some((byte, affinity, inside)) = self.selectable_text_affinity_at(id, point, true)
        else {
            return false;
        };
        let entries = self.selectable_texts_in_area(area);
        let (Some(anchor_index), Some(target_index)) = (
            selection_member_index(
                &entries,
                StaticSelectionPoint {
                    element: anchor,
                    byte: anchor_unit.start(),
                    affinity: TextAffinity::Downstream,
                },
            ),
            selection_member_index(
                &entries,
                StaticSelectionPoint {
                    element: id,
                    byte,
                    affinity,
                },
            ),
        ) else {
            return false;
        };
        // Flutter does not expand a point snapped from outside to the
        // neighboring word: the fragment boundary itself owns that edge.
        let (unit_start, unit_end) = if !inside {
            (byte, byte)
        } else if paragraph {
            selectable_paragraph_boundary(text, byte, affinity)
        } else {
            incular_text::word_boundary_at(text, byte)
        };
        let (anchor_point, extent) = if (target_index, byte) >= (anchor_index, anchor_unit.end()) {
            (anchor_unit.start(), unit_end)
        } else if (target_index, byte) < (anchor_index, anchor_unit.start()) {
            (anchor_unit.end(), unit_start)
        } else if self.static_selections.get(&area).is_some_and(|previous| {
            // A drag returning to its original unit still has the same
            // active edge. Reversing it here would flip the directed range
            // even though no boundary was crossed.
            previous.anchor.element == anchor && previous.anchor.byte == anchor_unit.end()
        }) {
            (anchor_unit.end(), anchor_unit.start())
        } else {
            (anchor_unit.start(), anchor_unit.end())
        };
        self.static_selections.insert(
            area,
            StaticSelection {
                area,
                anchor: StaticSelectionPoint {
                    element: anchor,
                    byte: anchor_point,
                    affinity: incular_text::TextAffinity::Downstream,
                },
                extent: StaticSelectionPoint {
                    element: id,
                    byte: extent,
                    affinity: incular_text::TextAffinity::Downstream,
                },
            },
        );
        self.sync_static_selection(area);
        true
    }
    /// Moves the active static-text selection by one grapheme cluster. Only
    /// selection state changes; there is no editable caret or IME route.
    pub fn selectable_text_move(&mut self, id: ElementId, right: bool, extend: bool) -> bool {
        let Some(area) = self.selection_area_ancestor(id) else {
            return false;
        };
        let Some(text) = self.selectable_text_value(id) else {
            return false;
        };
        let current = self
            .static_selections
            .get(&area)
            .copied()
            .filter(|selection| selection.extent.element == id)
            .map(|selection| selection.extent.byte)
            .unwrap_or(0);
        let byte = TextBoundaryKind::Character.move_beyond(text, current, right);
        let point = StaticSelectionPoint {
            element: id,
            byte,
            affinity: incular_text::TextAffinity::Downstream,
        };
        let anchor = if extend {
            self.static_selections
                .get(&area)
                .copied()
                .map(|selection| selection.anchor)
                .unwrap_or(point)
        } else {
            point
        };
        self.static_selections.insert(
            area,
            StaticSelection {
                area,
                anchor,
                extent: point,
            },
        );
        self.sync_static_selection(area);
        true
    }
    pub fn selectable_text_move_to_edge(&mut self, id: ElementId, end: bool, extend: bool) -> bool {
        let Some(area) = self.selection_area_ancestor(id) else {
            return false;
        };
        let Some(text) = self.selectable_text_value(id) else {
            return false;
        };
        let point = StaticSelectionPoint {
            element: id,
            byte: if end { text.len() } else { 0 },
            affinity: incular_text::TextAffinity::Downstream,
        };
        let anchor = if extend {
            self.static_selections
                .get(&area)
                .copied()
                .map(|selection| selection.anchor)
                .unwrap_or(point)
        } else {
            point
        };
        self.static_selections.insert(
            area,
            StaticSelection {
                area,
                anchor,
                extent: point,
            },
        );
        self.sync_static_selection(area);
        true
    }
    /// The text of a `SelectableText` and its selection: the area's static
    /// selection when both ends lie in this text, else a caret at its
    /// selection extent within it (at the start when it lies elsewhere).
    /// The flag reports an anchor in another text of the same area, which
    /// [`Self::selectable_text_set_extent`] keeps.
    #[must_use]
    pub fn selectable_text_editing_value(
        &self,
        id: ElementId,
    ) -> Option<(String, TextSelection, bool)> {
        let area = self.selection_area_ancestor(id)?;
        let text = self.selectable_text_value(id)?.to_owned();
        Some(match self.static_selections.get(&area).copied() {
            Some(selection) if selection.extent.element == id => {
                if selection.anchor.element == id {
                    let selection =
                        TextSelection::new(selection.anchor.byte, selection.extent.byte);
                    (text, selection, false)
                } else {
                    (text, TextSelection::collapsed(selection.extent.byte), true)
                }
            }
            _ => (text, TextSelection::collapsed(0), false),
        })
    }
    /// Moves the selection extent to `byte` in a `SelectableText`, keeping
    /// the area's anchor wherever it is.
    pub fn selectable_text_set_extent(&mut self, id: ElementId, byte: usize) -> bool {
        let Some(area) = self.selection_area_ancestor(id) else {
            return false;
        };
        let Some(text) = self.selectable_text_value(id) else {
            return false;
        };
        let extent = StaticSelectionPoint {
            element: id,
            byte: valid_boundary(text, byte.min(text.len())),
            affinity: incular_text::TextAffinity::Downstream,
        };
        let anchor = self
            .static_selections
            .get(&area)
            .map_or(extent, |selection| selection.anchor);
        self.static_selections.insert(
            area,
            StaticSelection {
                area,
                anchor,
                extent,
            },
        );
        self.sync_static_selection(area);
        true
    }
    /// Replaces the area's static selection with `selection` inside one
    /// `SelectableText`.
    pub fn selectable_text_select(&mut self, id: ElementId, selection: TextSelection) -> bool {
        let Some(area) = self.selection_area_ancestor(id) else {
            return false;
        };
        self.keyboard_selection_carets.remove(&area);
        let Some(text) = self.selectable_text_value(id) else {
            return false;
        };
        let len = text.len();
        let has_inline = self.elements.get(id.0).is_some_and(|element| {
            matches!(
                element.widget.kind(),
                WidgetKind::Text {
                    inline: Some(_),
                    ..
                }
            )
        });
        let entries =
            (has_inline && !selection.is_collapsed()).then(|| self.selectable_texts_in_area(area));
        let point = |byte: usize| {
            let byte = valid_boundary(text, byte.min(len));
            if let Some(entries) = &entries
                && (byte == 0 || byte == len)
                && !entries.iter().any(|member| {
                    member.element == id && (member.range.start..=member.range.end).contains(&byte)
                })
            {
                let mut group = entries.iter().filter(|member| {
                    let mut current = Some(member.element);
                    while let Some(element) = current {
                        if element == id {
                            return true;
                        }
                        current = self.parent(element);
                    }
                    false
                });
                if let Some(member) = if byte == 0 {
                    group.next()
                } else {
                    group.next_back()
                } {
                    return StaticSelectionPoint {
                        element: member.element,
                        byte: if byte == 0 {
                            member.range.start
                        } else {
                            member.range.end
                        },
                        affinity: if byte == 0 {
                            TextAffinity::Downstream
                        } else {
                            TextAffinity::Upstream
                        },
                    };
                }
            }
            StaticSelectionPoint {
                element: id,
                byte,
                affinity: TextAffinity::Downstream,
            }
        };
        let anchor = point(selection.base);
        let extent = point(selection.extent);
        self.static_selections.insert(
            area,
            StaticSelection {
                area,
                anchor,
                extent,
            },
        );
        self.sync_static_selection(area);
        true
    }
    /// [`Self::text_field_line_boundary`] for a `SelectableText`.
    #[must_use]
    pub fn selectable_text_line_boundary(
        &self,
        id: ElementId,
        offset: usize,
        forward: bool,
        continues_at_wrap: bool,
    ) -> Option<usize> {
        let layout = self
            .renders
            .get(self.render_id(id)?.0)?
            .text_layout_cloned()?;
        let text = self.selectable_text_value(id)?;
        line_boundary(
            layout.as_ref(),
            text,
            offset,
            incular_text::TextAffinity::Downstream,
            forward,
            continues_at_wrap,
        )
        .map(|(offset, _)| offset)
    }
    /// The offset one line above or below `offset` in a `SelectableText` at
    /// the same caret x, or `None` on its first or last line.
    #[must_use]
    pub fn selectable_text_adjacent_line(
        &self,
        id: ElementId,
        offset: usize,
        down: bool,
    ) -> Option<usize> {
        let layout = self
            .renders
            .get(self.render_id(id)?.0)?
            .text_layout_cloned()?;
        let layout: &dyn TextGeometry = layout.as_ref();
        let line = line_for_byte(layout, offset);
        let target = if down {
            line.checked_add(1)
                .filter(|line| *line < layout.line_count())?
        } else {
            line.checked_sub(1)?
        };
        let x =
            line_caret_x_for_affinity(layout, line, offset, incular_text::TextAffinity::Downstream);
        Some(caret_for_line_position(layout, target, x).0)
    }
    pub fn selectable_text_select_all(&mut self, id: ElementId) -> bool {
        let Some(area) = self.selection_area_ancestor(id) else {
            return false;
        };
        self.keyboard_selection_carets.remove(&area);
        let entries = self.selectable_texts_in_area(area);
        let Some(first) = entries.first().copied() else {
            return false;
        };
        let Some(last) = entries.last().copied() else {
            return false;
        };
        self.static_selections.insert(
            area,
            StaticSelection {
                area,
                anchor: StaticSelectionPoint {
                    element: first.element,
                    byte: first.range.start,
                    affinity: incular_text::TextAffinity::Downstream,
                },
                extent: StaticSelectionPoint {
                    element: last.element,
                    byte: last.range.end,
                    affinity: incular_text::TextAffinity::Downstream,
                },
            },
        );
        self.sync_static_selection(area);
        true
    }
    /// Removes the region's selection and all of its paragraph highlights.
    /// A collapsed selection is different: it still preserves an anchor.
    #[doc(hidden)]
    pub fn selectable_text_clear_selection(&mut self, id: ElementId) -> bool {
        let Some(area) = self.selection_area_ancestor(id) else {
            return false;
        };
        self.keyboard_selection_carets.remove(&area);
        self.paragraph_word_origins.remove(&area);
        let pending = self.pending_pointer_selection_edges.remove(&area).is_some();
        if self.static_selections.remove(&area).is_none() {
            return pending;
        }
        self.sync_static_selection(area);
        true
    }

    #[must_use]
    pub fn selectable_text_selected_text(&self, id: ElementId) -> Option<String> {
        let area = self.selection_area_ancestor(id)?;
        if let Some(controller) = self.selection_area_controller(area) {
            return Some(controller.selected_text());
        }
        let selection = self.static_selections.get(&area).copied()?;
        let entries = self.selectable_texts_in_area(area);
        Some(static_selection_text(self, &entries, selection))
    }
    /// Whether both region selection edges are set, including a caret.
    #[doc(hidden)]
    pub fn selectable_text_has_region_selection(&self, id: ElementId) -> bool {
        self.selection_area_ancestor(id)
            .is_some_and(|area| self.static_selections.contains_key(&area))
    }

    /// The selectable text around `id`, but not from inside its toolbar.
    pub(super) fn selectable_text_ancestor(&self, mut id: ElementId) -> Option<ElementId> {
        loop {
            if self.is_selection_label(id) {
                return Some(id);
            }
            if self.is_text_toolbar_surface(id) {
                return None;
            }
            id = self.parent(id)?;
        }
    }
    /// Whether this mounted element owns the region's independent focus.
    #[doc(hidden)]
    pub fn is_selectable_region_focus(&self, id: ElementId) -> bool {
        self.elements.get(id.0).is_some_and(|entry| {
            matches!(
                entry.widget.kind(),
                WidgetKind::SelectionArea {
                    focus_node: Some(_),
                    ..
                },
            )
        })
    }

    pub(super) fn selection_area_ancestor(&self, mut id: ElementId) -> Option<ElementId> {
        let selectable = id;
        if self
            .elements
            .get(id.0)
            .is_some_and(|entry| matches!(entry.widget.kind(), WidgetKind::SelectionArea { .. }))
        {
            return Some(id);
        }
        if !self.is_selection_label(id) {
            return None;
        }
        loop {
            if let Some(policy) = self.selection_boundary_policy(id) {
                return policy
                    .accepts_children()
                    .then(|| self.selection_command_owner(id));
            }
            let Some(parent) = self.parent(id) else {
                // A standalone SelectableText is its own one-label region.
                return Some(selectable);
            };
            id = parent;
        }
    }
    /// An enabled proxy shares the command owner of its registrar. An
    /// explicit external registrar, SelectionArea or listener with its own
    /// interaction state remains a separate command boundary.
    fn selection_command_owner(&self, mut area: ElementId) -> ElementId {
        while self.elements.get(area.0).is_some_and(|element| {
            matches!(element.widget.kind(), WidgetKind::SelectionContainer { delegate, .. }
                if delegate.is_enabled())
        }) && self.external_selection_registrar(area).is_none()
        {
            let mut next = self.parent(area);
            while let Some(parent) = next {
                if self.selection_boundary_policy(parent).is_some() {
                    break;
                }
                next = self.parent(parent);
            }
            let Some(parent) = next.filter(|&parent| {
                self.selection_boundary_policy(parent)
                    .is_some_and(SelectableChildPolicy::accepts_children)
            }) else {
                break;
            };
            area = parent;
        }
        area
    }

    fn selection_boundary_policy(&self, id: ElementId) -> Option<SelectableChildPolicy> {
        match self.elements.get(id.0)?.widget.kind() {
            WidgetKind::SelectionArea { .. } => Some(SelectableChildPolicy::All),
            WidgetKind::SelectionContainer { delegate, .. }
            | WidgetKind::SelectionListener { delegate, .. } => Some(delegate.policy()),
            _ => None,
        }
    }
    pub(super) fn selection_area_controller(
        &self,
        id: ElementId,
    ) -> Option<SelectionAreaController> {
        match self.elements.get(id.0)?.widget.kind() {
            WidgetKind::SelectionArea { controller, .. } => Some(controller.clone()),
            WidgetKind::SelectionContainer { delegate, .. }
            | WidgetKind::SelectionListener { delegate, .. } => Some(delegate.controller()),
            _ => None,
        }
    }
    pub(super) fn selectable_text_value(&self, id: ElementId) -> Option<&str> {
        match self.elements.get(id.0)?.widget.kind() {
            WidgetKind::SelectableText { text, .. } | WidgetKind::Text { text, .. } => {
                Some(text.as_str())
            }
            _ => None,
        }
    }
    fn push_visible_inline_selection_children(&self, element: &Element, work: &mut Vec<ElementId>) {
        let visible = self
            .renders
            .get(element.render.0)
            .and_then(|render| render.inline_visible_children());
        work.extend(element.children.iter().rev().copied().filter(|child| {
            visible.is_none_or(|visible| {
                self.elements
                    .get(child.0)
                    .is_some_and(|entry| visible.contains(&entry.render))
            })
        }));
    }

    fn selectable_texts_in_area(&self, area: ElementId) -> Vec<SelectionMember> {
        self.selection_command_members(area, false, true).0
    }

    fn selection_viewport_group(&self, element: &Element) -> bool {
        self.renders.get(element.render.0).is_some_and(|render| {
            matches!(
                render.object.kind(),
                RenderKind::Scroll { .. }
                    | RenderKind::SliverViewport { .. }
                    | RenderKind::ListWheelScrollView { .. }
            )
        })
    }

    /// Orders only direct selectable members. A nested container or viewport
    /// is one spatial group; its descendants are ordered within that group.
    fn selection_command_children(&self, area: ElementId, visual_order: bool) -> Vec<ElementId> {
        let Some(element) = self.elements.get(area.0) else {
            return Vec::new();
        };
        self.selection_command_children_from(
            element.children.iter().rev().copied().collect(),
            visual_order,
        )
    }

    fn selection_command_children_from(
        &self,
        mut work: Vec<ElementId>,
        visual_order: bool,
    ) -> Vec<ElementId> {
        let mut direct = Vec::new();
        while let Some(id) = work.pop() {
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            match element.widget.kind() {
                WidgetKind::Text { .. } if owns_only_inline_selection_children(&element.widget) => {
                    self.push_visible_inline_selection_children(element, &mut work);
                }
                WidgetKind::SelectableText { text, .. } | WidgetKind::Text { text, .. } => {
                    if !text.is_empty() {
                        direct.push(id);
                    }
                }
                WidgetKind::SelectionContainer { delegate, .. } => {
                    if delegate.is_enabled() && self.external_selection_registrar(id).is_none() {
                        direct.push(id);
                    }
                }
                WidgetKind::SelectionArea { .. } | WidgetKind::SelectionListener { .. } => {}
                _ if self.selection_viewport_group(element) => direct.push(id),
                _ => work.extend(element.children.iter().rev().copied()),
            }
        }
        if visual_order && direct.len() > 1 {
            let mut spatial: Vec<_> = direct
                .iter()
                .map(|&id| ScreenSelectable {
                    id,
                    bounds: self.element_bounds(id).unwrap_or_default(),
                })
                .collect();
            sort_in_screen_order(&mut spatial);
            for (id, item) in direct.iter_mut().zip(spatial) {
                *id = item.id;
            }
        }
        direct
    }

    /// Layout order of the actual leaf targets of a selection command. A
    /// connected child proxy is one registrar entry but forwards to its leaves.
    /// Each proxy owns one contiguous slice, recorded at traversal exit.
    fn selection_command_members(
        &self,
        area: ElementId,
        project_to_proxies: bool,
        visual_order: bool,
    ) -> (Vec<SelectionMember>, Vec<SelectionProxyRange>) {
        enum Work {
            Enter(ElementId),
            Text(SelectionMember),
            Finish(ElementId, usize),
        }
        let Some(element) = self.elements.get(area.0) else {
            return (Vec::new(), Vec::new());
        };
        let Some(policy) = self.selection_boundary_policy(area) else {
            let standalone = match element.widget.kind() {
                WidgetKind::SelectableText { text, .. } => vec![SelectionMember {
                    element: area,
                    range: TextRange::new(0, text.len()),
                }],
                _ => Vec::new(),
            };
            return (standalone, Vec::new());
        };
        if !policy.accepts_children() {
            return (Vec::new(), Vec::new());
        }

        let mut entries = Vec::new();
        let mut proxies = Vec::new();
        let mut work: Vec<_> = self
            .selection_command_children(area, visual_order)
            .into_iter()
            .rev()
            .map(Work::Enter)
            .collect();
        while let Some(next) = work.pop() {
            let id = match next {
                Work::Enter(id) => id,
                Work::Text(member) => {
                    entries.push(member);
                    continue;
                }
                Work::Finish(id, start) => {
                    proxies.push((id, start..entries.len()));
                    continue;
                }
            };
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            match element.widget.kind() {
                WidgetKind::Text {
                    text,
                    inline: Some(_),
                    ..
                } => {
                    let Some(render) = self.renders.get(element.render.0) else {
                        continue;
                    };
                    let RenderKind::Text {
                        inline: Some(inline),
                        ..
                    } = render.object.kind()
                    else {
                        continue;
                    };
                    let mut end = text.len();
                    // A mixed paragraph occupies one spatial group, but the
                    // visible children and its own text are selectable in
                    // source order inside that group.
                    for (slot, span) in inline.placeholders.iter().enumerate().rev() {
                        let after = span.index + '\u{fffc}'.len_utf8();
                        if after < end {
                            work.push(Work::Text(SelectionMember {
                                element: id,
                                range: TextRange::new(after, end),
                            }));
                        }
                        if let Some(child) =
                            self.placed_inline_selection_child(element, render, inline, slot)
                        {
                            work.extend(
                                self.selection_command_children_from(vec![child], visual_order)
                                    .into_iter()
                                    .rev()
                                    .map(Work::Enter),
                            );
                        }
                        end = span.index;
                    }
                    if end > 0 {
                        work.push(Work::Text(SelectionMember {
                            element: id,
                            range: TextRange::new(0, end),
                        }));
                    }
                }
                WidgetKind::SelectableText { text, .. } | WidgetKind::Text { text, .. } => {
                    entries.push(SelectionMember {
                        element: id,
                        range: TextRange::new(0, text.len()),
                    });
                }
                WidgetKind::SelectionContainer { .. } => {
                    if project_to_proxies {
                        work.push(Work::Finish(id, entries.len()));
                    }
                    work.extend(
                        self.selection_command_children(id, visual_order)
                            .into_iter()
                            .rev()
                            .map(Work::Enter),
                    );
                }
                _ if self.selection_viewport_group(element) => {
                    // A cached row can have a world position before a sibling
                    // above the viewport. Do not let it escape the viewport's
                    // ordered selection group, even though it still registers.
                    work.extend(
                        self.selection_command_children(id, visual_order)
                            .into_iter()
                            .rev()
                            .map(Work::Enter),
                    );
                }
                _ => {}
            }
        }
        (entries, proxies)
    }

    fn placed_inline_selection_child(
        &self,
        element: &Element,
        render: &RenderNode,
        inline: &InlinePlaceholders,
        slot: usize,
    ) -> Option<ElementId> {
        let child = *element
            .children
            .get(inline.slots.iter().position(|&index| index == slot)?)?;
        let visible = render.inline_visible_children();
        let child_render = self.render_id(child)?;
        visible
            .is_none_or(|visible| visible.contains(&child_render))
            .then_some(child)
    }

    /// Direct label entries and, optionally, child proxy containers. An owned
    /// SelectionArea remains an independent region, and a disabled container
    /// blocks both its own registration and its descendants.
    fn selection_registry_members(&self, area: ElementId) -> (Vec<ElementId>, Vec<ElementId>) {
        let Some(element) = self.elements.get(area.0) else {
            return (Vec::new(), Vec::new());
        };
        if !self
            .selection_boundary_policy(area)
            .is_some_and(SelectableChildPolicy::accepts_children)
        {
            return (Vec::new(), Vec::new());
        }

        let mut entries = Vec::new();
        let mut proxies = Vec::new();
        let mut work: Vec<_> = element.children.iter().rev().copied().collect();
        while let Some(current) = work.pop() {
            let Some(element) = self.elements.get(current.0) else {
                continue;
            };
            match element.widget.kind() {
                WidgetKind::Text { .. } if owns_only_inline_selection_children(&element.widget) => {
                    self.push_visible_inline_selection_children(element, &mut work);
                }
                WidgetKind::SelectableText { text, .. } | WidgetKind::Text { text, .. } => {
                    if !text.is_empty() {
                        entries.push(current);
                        if matches!(
                            element.widget.kind(),
                            WidgetKind::Text {
                                inline: Some(_),
                                ..
                            }
                        ) {
                            self.push_visible_inline_selection_children(element, &mut work);
                        }
                    }
                }
                WidgetKind::SelectionContainer { delegate, .. }
                | WidgetKind::SelectionListener { delegate, .. } => {
                    if delegate.is_enabled() {
                        proxies.push(current);
                    }
                }
                WidgetKind::SelectionArea { .. } => {}
                _ => work.extend(element.children.iter().rev().copied()),
            }
        }
        (entries, proxies)
    }

    fn sync_selection_keep_alive(
        &mut self,
        area: ElementId,
        entries: &[SelectionMember],
        selection: Option<StaticSelection>,
    ) {
        let slice = selection
            .filter(|selection| selection.anchor != selection.extent)
            .and_then(|selection| SelectionSlice::new(self, entries, selection));
        let Some(slice) = slice else {
            self.selection_keep_alives.remove(&area);
            return;
        };
        let mut leases = self.selection_keep_alives.remove(&area).unwrap_or_default();
        // A paragraph can contribute more than one member via inline
        // children. The retained lease belongs to the paragraph, not the
        // individual fragment. Keep both edge owners even when one edge
        // touches a fragment boundary without selecting bytes from it.
        for (index, &member) in entries
            .iter()
            .enumerate()
            .take(slice.last.0 + 1)
            .skip(slice.first.0)
        {
            let id = member.element;
            if leases.get(&id).is_some_and(|lease| lease.seen)
                || (index != slice.first.0
                    && index != slice.last.0
                    && slice.range(index, member.range).is_none())
            {
                continue;
            }
            let Some(element) = self.elements.get(id.0) else {
                continue;
            };
            let has_row_scope = std::iter::successors(Some(id), |&id| self.parent(id)).any(|id| {
                self.elements
                    .get(id.0)
                    .is_some_and(|entry| entry.widget.has_automatic_keep_alive_scope())
            });
            if !has_row_scope {
                continue;
            }
            let context = BuildContext::new(&element.build_context);
            let dispatcher = crate::NotificationDispatcher::of(&context);
            if let Some(lease) = leases.get_mut(&id)
                && lease.handle.has_listeners()
                && lease.route.matches(&dispatcher)
            {
                lease.seen = true;
                continue;
            }
            let handle = crate::KeepAliveHandle::new();
            let route = dispatcher.route();
            dispatcher.dispatch(&crate::KeepAliveNotification::new(handle.clone()));
            if handle.has_listeners() {
                leases.insert(
                    id,
                    SelectionKeepAlive {
                        handle,
                        route,
                        seen: true,
                    },
                );
            }
        }
        leases.retain(|_, lease| std::mem::take(&mut lease.seen));
        if !leases.is_empty() {
            self.selection_keep_alives.insert(area, leases);
        }
    }

    pub(super) fn sync_static_selection(&mut self, area: ElementId) {
        let selection = self.static_selections.get(&area).copied();
        if !self.paragraph_word_origins.is_empty()
            && self
                .paragraph_word_origins
                .get(&area)
                .is_some_and(|&(_, _, committed)| Some(committed) != selection)
        {
            self.paragraph_word_origins.remove(&area);
        }
        if selection.is_some() && !self.pending_pointer_selection_edges.is_empty() {
            self.pending_pointer_selection_edges.remove(&area);
        }
        if self
            .keyboard_selection_carets
            .get(&area)
            .is_some_and(|state| Some(state.selection) != selection)
        {
            self.keyboard_selection_carets.remove(&area);
        }
        let (entries, proxies) = self.selection_command_members(area, true, selection.is_some());
        self.sync_selection_keep_alive(area, &entries, selection);
        let painted = if selection.is_some() {
            self.selection_paint_order.insert(area, entries.clone());
            true
        } else {
            self.selection_paint_order.remove(&area).is_some()
        };
        let indexes = if proxies.is_empty() {
            None
        } else {
            selection.and_then(|selection| {
                let locate = |point: StaticSelectionPoint| selection_member_index(&entries, point);
                Some((
                    selection,
                    locate(selection.anchor)?,
                    locate(selection.extent)?,
                ))
            })
        };
        let mut fragments = selection.and_then(|selection| {
            let custom = self.selection_content_combiner(area).is_some()
                || proxies
                    .iter()
                    .any(|(proxy, _)| self.selection_content_combiner(*proxy).is_some());
            custom.then(|| {
                let slice = SelectionSlice::new(self, &entries, selection);
                entries
                    .iter()
                    .enumerate()
                    .map(|(index, member)| {
                        let range = slice?.range(index, member.range)?;
                        self.selectable_text_value(member.element)
                            .and_then(|text| text.get(range.start..range.end))
                            .map(Cow::Borrowed)
                    })
                    .collect::<Vec<_>>()
            })
        });
        // Child delegates receive their local range, not all the parent's
        // text, before the outer selection callback fires. Collapse each
        // proxy's formatted fragments into one part for its own parent.
        for (proxy, range) in proxies {
            let children = &entries[range.clone()];
            let local = indexes.and_then(|(selection, anchor, extent)| {
                self.project_selection(proxy, children, range.start, anchor, extent, selection)
            });
            let content = fragments.as_mut().and_then(|fragments| {
                if range.is_empty() {
                    return None;
                }
                let pieces = &mut fragments[range];
                let content = self.combine_selection_fragments(proxy, pieces);
                pieces.fill(None);
                if !content.is_empty() {
                    pieces[0] = Some(Cow::Owned(content.clone()));
                }
                Some(content)
            });
            self.update_selection_snapshot(proxy, children, local, content);
        }
        let content = fragments
            .as_ref()
            .map(|parts| self.combine_selection_fragments(area, parts));
        self.update_selection_snapshot(area, &entries, selection, content);
        drop(fragments);
        if !painted {
            return;
        }
        for member in entries {
            if let Some(render) = self.render_id(member.element) {
                self.mark_render_paint(render);
            }
        }
    }

    fn selection_content_combiner(
        &self,
        area: ElementId,
    ) -> Option<&crate::selection::SelectedContentCombiner> {
        match self.elements.get(area.0)?.widget.kind() {
            WidgetKind::SelectionContainer { delegate, .. } => delegate.content_combiner(),
            _ => None,
        }
    }

    fn combine_selection_fragments(
        &self,
        area: ElementId,
        pieces: &[Option<Cow<'_, str>>],
    ) -> String {
        let present = pieces.iter().flatten().map(Cow::as_ref);
        if let Some(combine) = self.selection_content_combiner(area) {
            let parts: Vec<_> = present.collect();
            if parts.is_empty() {
                String::new()
            } else {
                combine(&parts)
            }
        } else {
            present.collect()
        }
    }

    fn update_selection_snapshot(
        &self,
        area: ElementId,
        entries: &[SelectionMember],
        selection: Option<StaticSelection>,
        content: Option<String>,
    ) {
        let Some(controller) = self.selection_area_controller(area) else {
            return;
        };
        if let Some(selection) = selection.filter(|_| !entries.is_empty()) {
            let content =
                content.unwrap_or_else(|| static_selection_text(self, entries, selection));
            let geometry = self.selection_geometry(area, entries, selection);
            let range = selection_content_range(self, entries, selection);
            controller.set_selection_snapshot(content, range, geometry);
        } else {
            controller.clear_selection();
        }
    }

    fn project_selection(
        &self,
        area: ElementId,
        children: &[SelectionMember],
        first_index: usize,
        anchor: usize,
        extent: usize,
        selection: StaticSelection,
    ) -> Option<StaticSelection> {
        let first = *children.first()?;
        let last = *children.last()?;
        let last_index = first_index + children.len() - 1;
        if anchor.max(extent) < first_index || anchor.min(extent) > last_index {
            return None;
        }
        let clip = |point: StaticSelectionPoint, index: usize| {
            if index < first_index {
                StaticSelectionPoint {
                    element: first.element,
                    byte: first.range.start,
                    affinity: TextAffinity::Downstream,
                }
            } else if index > last_index {
                StaticSelectionPoint {
                    element: last.element,
                    byte: last.range.end,
                    affinity: TextAffinity::Upstream,
                }
            } else {
                point
            }
        };
        Some(StaticSelection {
            area,
            anchor: clip(selection.anchor, anchor),
            extent: clip(selection.extent, extent),
        })
    }
    pub(super) fn static_selection_range(&self, element: ElementId) -> Option<TextRange> {
        let area = self.selection_area_ancestor(element)?;
        let selection = self.static_selections.get(&area).copied()?;
        if let Some(entries) = self.selection_paint_order.get(&area) {
            return selected_member_ranges(self, entries, selection, element)
                .reduce(|a, b| TextRange::new(a.start.min(b.start), a.end.max(b.end)));
        }
        let entries = self.selectable_texts_in_area(selection.area);
        selected_member_ranges(self, &entries, selection, element)
            .reduce(|a, b| TextRange::new(a.start.min(b.start), a.end.max(b.end)))
    }

    /// Current individual retained render-paragraph selections, in UTF-8
    /// coordinates. Direction is preserved for each selected member, and the
    /// paragraph owning a collapsed selection reports its zero-width range.
    #[doc(hidden)]
    pub fn retained_paragraph_selections(&self, element: ElementId) -> Vec<TextSelection> {
        let Some(area) = self.selection_area_ancestor(element) else {
            return Vec::new();
        };
        let Some(selection) = self.static_selections.get(&area).copied() else {
            return Vec::new();
        };
        let Some(entries) = self.selection_paint_order.get(&area) else {
            return Vec::new();
        };
        let Some(slice) = SelectionSlice::new(self, entries, selection) else {
            return Vec::new();
        };
        let mut ranges: Vec<_> = selected_member_ranges(self, entries, selection, element)
            .map(|range| {
                if slice.backward {
                    TextSelection::new(range.end, range.start)
                } else {
                    TextSelection::new(range.start, range.end)
                }
            })
            .collect();
        if slice.first == slice.last && entries[slice.first.0].element == element {
            ranges.push(TextSelection::collapsed(slice.first.1));
        }
        if let Some(state) = self.keyboard_selection_carets.get(&area)
            && state.selection == selection
        {
            ranges.extend(state.collapsed.iter().filter_map(|&point| {
                (point.element == element && selection_member_index(entries, point).is_some())
                    .then_some(TextSelection::collapsed(point.byte))
            }));
            ranges.compact_sort_by_key(|selection| (selection.start(), selection.end()));
            ranges.dedup();
        }
        ranges
    }

    fn selection_geometry(
        &self,
        area: ElementId,
        entries: &[SelectionMember],
        selection: StaticSelection,
    ) -> SelectionGeometry {
        let has_content = !entries.is_empty();
        let status = if selection.anchor == selection.extent {
            SelectionStatus::Collapsed
        } else {
            SelectionStatus::Uncollapsed
        };
        let area_transform = self
            .render_id(area)
            .and_then(|render| self.render_world_transform(render).inverse())
            .unwrap_or(CoreTransform::IDENTITY);
        let mut rects = Vec::new();
        if let Some(slice) = SelectionSlice::new(self, entries, selection) {
            for (index, member) in entries.iter().enumerate() {
                let Some(range) = slice.range(index, member.range) else {
                    continue;
                };
                let Some(render) = self.render_id(member.element) else {
                    continue;
                };
                let Some(layout) = self
                    .renders
                    .get(render.0)
                    .and_then(RenderNode::text_layout_cloned)
                else {
                    continue;
                };
                let local_rects = selection_rects(&layout, range, 0., 0., 0.);
                if let Some(matrix) = self.selection_paint_matrix(area, member.element, render) {
                    rects.extend(
                        local_rects
                            .map(|rect| super::layout::project_paint_matrix_rect(matrix, rect))
                            .filter(|rect| rect.size.width > 0. && rect.size.height > 0.),
                    );
                } else {
                    let transform = area_transform.then(self.render_world_transform(render));
                    rects.extend(local_rects.map(|rect| transform.transform_rect_bbox(rect)));
                }
            }
        }
        let backward =
            SelectionSlice::new(self, entries, selection).is_some_and(|slice| slice.backward);
        let start_selection_point = self.selection_point(
            area,
            entries,
            selection,
            if !backward {
                selection.anchor
            } else {
                selection.extent
            },
            SelectionHandleType::Left,
        );
        let end_selection_point = self.selection_point(
            area,
            entries,
            selection,
            if !backward {
                selection.extent
            } else {
                selection.anchor
            },
            SelectionHandleType::Right,
        );
        let (start_selection_point, end_selection_point) = if status == SelectionStatus::Collapsed {
            (
                self.selection_point(
                    area,
                    entries,
                    selection,
                    selection.anchor,
                    SelectionHandleType::Collapsed,
                ),
                None,
            )
        } else {
            (start_selection_point, end_selection_point)
        };
        SelectionGeometry {
            start_selection_point,
            end_selection_point,
            selection_rects: rects,
            status,
            has_content,
        }
    }

    fn selection_point(
        &self,
        area: ElementId,
        entries: &[SelectionMember],
        _selection: StaticSelection,
        point: StaticSelectionPoint,
        handle_type: SelectionHandleType,
    ) -> Option<SelectionPoint> {
        selection_member_index(entries, point)?;
        let render = self.render_id(point.element)?;
        let layout = self.renders.get(render.0)?.text_layout()?.as_ref();
        let (x, y, line_height) = caret_geometry(layout, point.byte, point.affinity);
        // Selection markers attach to the bottom of the caret, while
        // the caret query itself describes the top of the line.
        let anchor = Offset::new(x, y + line_height);
        let position =
            if let Some(matrix) = self.selection_paint_matrix(area, point.element, render) {
                let projected = matrix.transform_point(incular_core::Point64::new(
                    f64::from(anchor.x),
                    f64::from(anchor.y),
                ));
                let position = Offset::new(projected.x as f32, projected.y as f32);
                if !(position.x.is_finite() && position.y.is_finite()) {
                    return None;
                }
                position
            } else {
                let area_transform = self
                    .render_id(area)
                    .and_then(|render| self.render_world_transform(render).inverse())
                    .unwrap_or(CoreTransform::IDENTITY);
                area_transform
                    .then(self.render_world_transform(render))
                    .transform_point(anchor)
            };
        Some(SelectionPoint {
            local_position: position,
            line_height,
            handle_type,
        })
    }

    fn selection_paint_matrix(
        &self,
        area: ElementId,
        element: ElementId,
        render: RenderObjectId,
    ) -> Option<incular_core::Matrix4> {
        if !self.has_projective_paint_ancestor(render, true) {
            return None;
        }
        self.element_paint_matrix_to(element, Some(self.element_address(area)?))
            .ok()
    }

    fn external_selection_registrar(&self, id: ElementId) -> Option<crate::SelectionRegistrar> {
        let element = self.elements.get(id.0)?;
        let WidgetKind::SelectionContainer {
            delegate,
            registrar,
            ..
        } = element.widget.kind()
        else {
            return None;
        };
        if !delegate.is_enabled() {
            return None;
        }
        if let Some(registrar) = registrar {
            return Some(registrar.clone());
        }
        let mut current = element.parent;
        while let Some(parent) = current {
            let element = self.elements.get(parent.0)?;
            if self.selection_boundary_policy(parent).is_some() {
                return None;
            }
            if let Some(registrar) = element
                .environment_override
                .as_deref()
                .and_then(|scope| scope.value.downcast_ref::<crate::SelectionRegistrar>())
            {
                return Some(registrar.clone());
            }
            current = element.parent;
        }
        None
    }

    fn sync_external_selection_registration(&mut self, id: ElementId, has_content: bool) {
        let registrar = has_content
            .then(|| self.external_selection_registrar(id))
            .flatten();
        if self
            .selection_registrations
            .get(&id)
            .map(|lease| &lease.registrar)
            == registrar.as_ref()
        {
            return;
        }
        self.selection_registrations.remove(&id);
        if let Some(registrar) = registrar {
            self.selection_registrations
                .insert(id, registrar.register(self.tree_id, id));
        }
    }

    pub(super) fn refresh_selection_states(&mut self) {
        enum Work {
            Enter(ElementId),
            Finish(ElementId, Vec<ElementId>, Vec<ElementId>),
        }

        // A child proxy contributes one entry to its nearest accepting
        // registrar, but only while the proxy's own registry has content.
        // Resolve children before parents in this layout pass instead of
        // relying on the tracked bucket's iteration order or another frame.
        let areas: Vec<_> = self.tracked.selection_boundaries.iter().copied().collect();
        let mut work: Vec<_> = areas.iter().copied().map(Work::Enter).collect();
        let mut visited = FastHashSet::default();
        while let Some(next) = work.pop() {
            match next {
                Work::Enter(area) if visited.insert(area) => {
                    let (entries, proxies) = self.selection_registry_members(area);
                    let children = proxies.iter().copied().map(Work::Enter);
                    let start = work.len();
                    work.extend(children);
                    work.insert(start, Work::Finish(area, entries, proxies));
                }
                Work::Enter(_) => {}
                Work::Finish(area, entries, proxies) => {
                    if let Some(controller) = self.selection_area_controller(area) {
                        let nested = proxies
                            .iter()
                            .filter(|&&proxy| {
                                !self.selection_registrations.contains_key(&proxy)
                                    && self
                                        .selection_area_controller(proxy)
                                        .is_some_and(|child| child.registered_child_count() != 0)
                            })
                            .count();
                        let total = entries
                            .iter()
                            .map(|entry| {
                                let len = self.selectable_text_value(*entry).map_or(0, str::len);
                                self.render_id(*entry).map_or(0, |render| {
                                    self.paragraph_fragment_ranges(render, len).count()
                                })
                            })
                            .sum::<usize>()
                            + nested;
                        controller.set_registered_child_count(total);
                        self.sync_external_selection_registration(area, total != 0);
                    }
                }
            }
        }
        let owners: Vec<_> = areas
            .iter()
            .map(|&area| self.selection_command_owner(area))
            .collect();
        let projected: FastHashSet<_> = std::iter::zip(&areas, &owners)
            .filter_map(|(area, owner)| (area != owner).then_some(*owner))
            .collect();
        for (area, owner) in std::iter::zip(areas, owners) {
            if owner == area {
                // Without a selection, now or in the last frame, only what
                // observes the area is left to tell.
                if self.static_selections.contains_key(&area)
                    || self.selection_paint_order.contains_key(&area)
                    || projected.contains(&area)
                {
                    self.sync_static_selection(area);
                } else {
                    self.paragraph_word_origins.remove(&area);
                    self.keyboard_selection_carets.remove(&area);
                    self.selection_keep_alives.remove(&area);
                    self.update_selection_snapshot(area, &[], None, None);
                }
            } else {
                self.static_selections.remove(&area);
                self.paragraph_word_origins.remove(&area);
                if !self.pending_pointer_selection_edges.is_empty() {
                    self.pending_pointer_selection_edges.remove(&area);
                }
                self.selection_keep_alives.remove(&area);
                self.selection_paint_order.remove(&area);
            }
        }
    }
    /// Runs the logical cursor action advertised to assistive technology.
    #[doc(hidden)]
    pub fn move_text_accessibility_cursor(
        &self,
        id: ElementId,
        forward: bool,
        by_word: bool,
        extend: bool,
    ) -> bool {
        if !self.text_field_keyboard_selection_enabled(id) {
            return false;
        }
        let Some(element) = self.elements.get(id.0) else {
            return false;
        };
        let WidgetKind::TextField(spec) = element.widget.kind() else {
            return false;
        };
        let Some(selection) = spec.controller.selection_if_set() else {
            return false;
        };
        let target = spec.controller.with_value(|value| {
            let text = value.text.as_str();
            let caret = text.floor_char_boundary(selection.extent);
            let target = |text: &str, caret| {
                if by_word {
                    incular_text::accessibility_word_cursor(text, caret, forward)
                } else if forward {
                    text.get(caret..)?
                        .chars()
                        .next()
                        .map(|ch| caret + ch.len_utf8())
                } else {
                    text.get(..caret)?
                        .char_indices()
                        .next_back()
                        .map(|(offset, _)| offset)
                }
            };
            if !spec.obscure_text {
                return target(text, caret);
            }
            // Move on the mask, not the secret. A word action must not
            // reveal the placement of whitespace in a password.
            let mask = spec.obscuring_character;
            let displayed = utf16_units(&text[..caret]) * mask.len_utf8();
            let boundary =
                with_obscured(mask, utf16_units(text), |masked| target(masked, displayed))?;
            let affinity = if forward {
                incular_text::TextAffinity::Downstream
            } else {
                incular_text::TextAffinity::Upstream
            };
            Some(source_byte_at_utf16(
                text,
                boundary / mask.len_utf8(),
                affinity,
            ))
        });
        if let Some(target) = target {
            spec.controller.move_cursor(target, extend);
            true
        } else {
            false
        }
    }

    #[must_use]
    pub fn text_controller(&self, id: ElementId) -> Option<TextEditingController> {
        let render = self.render_id(id)?;
        match &self.renders.get(render.0)?.object.kind() {
            RenderKind::TextField(field) => Some(field.controller.clone()),
            _ => None,
        }
    }

    /// The optional widget controller for this particular editor.
    #[doc(hidden)]
    pub fn text_undo_action_controller(
        &self,
        id: ElementId,
    ) -> Option<crate::UndoHistoryController> {
        self.elements
            .get(id.0)?
            .widget
            .semantic_properties()
            .undo_action_controller
            .clone()
    }

    /// Returns the nearest [`UndoHistory`](crate::UndoHistory) capacity that
    /// wraps this text field. The value is kept on widget metadata so the
    /// renderer-neutral Widgets crate does not depend on Runtime.
    #[must_use]
    pub fn text_field_history_max_entries(&self, mut id: ElementId) -> Option<usize> {
        loop {
            let element = self.elements.get(id.0)?;
            if let Some(max_entries) = element
                .widget
                .semantic_properties()
                .undo_history_max_entries
            {
                return Some(max_entries);
            }
            id = element.parent?;
        }
    }

    /// Stable mounted client identifier without taking an editing snapshot.
    #[must_use]
    pub fn text_field_client_id(&self, id: ElementId) -> Option<u64> {
        matches!(
            self.elements.get(id.0)?.widget.kind(),
            WidgetKind::TextField(_)
        )
        .then_some((u64::from(id.0.generation()) << 32) | u64::from(id.0.index()))
    }

    /// Local size and world transform of the laid-out editable. The
    /// native IME caret rectangle is a separate piece of geometry.
    #[doc(hidden)]
    #[must_use]
    pub fn flutter_editable_size_and_transform(
        &self,
        id: ElementId,
    ) -> Option<(Size, CoreTransform)> {
        let (render, size) = self.laid_out_editable_render(id)?;
        Some((size, self.render_world_transform(render)))
    }

    /// A Flutter wire host receives the local editor rectangle and this
    /// full paint matrix, including perspective entries.
    #[doc(hidden)]
    #[must_use]
    pub fn flutter_editable_size_and_paint_matrix(
        &self,
        id: ElementId,
    ) -> Option<(Size, incular_core::Matrix4)> {
        let (render, size) = self.laid_out_editable_render(id)?;
        Some((
            size,
            self.render_world_paint_matrix_with_wheel_projection(render, true),
        ))
    }

    fn laid_out_editable_render(&self, id: ElementId) -> Option<(RenderObjectId, Size)> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        if !matches!(node.object.kind(), RenderKind::TextField(_))
            || node.dirty.contains(DirtyFlags::LAYOUT)
        {
            return None;
        }
        Some((render, node.size))
    }

    /// Captures the current text-input client state after layout. The runtime
    /// turns this into a platform command; native window handles never enter
    /// the retained tree.
    #[must_use]
    pub fn text_field_input_snapshot(&self, id: ElementId) -> Option<TextFieldInputSnapshot> {
        self.text_field_input_snapshot_with(id, true, EditableCaret::Visual)
    }

    /// [`Self::text_field_input_snapshot`] with an empty `text`: everything a
    /// caller needs to place the caret or configure the input client, without
    /// a copy of the field's whole content.
    #[must_use]
    pub fn text_field_input_geometry(&self, id: ElementId) -> Option<TextFieldInputSnapshot> {
        self.text_field_input_snapshot_with(id, false, EditableCaret::Visual)
    }

    /// Snapshot for the native input bridge. The candidate window starts at
    /// the logical start of a selection, not the active (visual) endpoint.
    /// Pass false for `with_text` when the committed value is unchanged.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_ime_snapshot(
        &self,
        id: ElementId,
        with_text: bool,
    ) -> Option<TextFieldInputSnapshot> {
        self.text_field_input_snapshot_with(id, with_text, EditableCaret::ImeAnchor)
    }

    /// The focused editor's presented typography for a Flutter protocol host.
    /// The font size stays in the editor's authored logical units, while the
    /// line height comes from the actual laid-out paragraph.
    #[doc(hidden)]
    #[must_use]
    pub fn flutter_text_field_style(
        &self,
        id: ElementId,
    ) -> Option<incular_platform::FlutterTextInputStyle> {
        use incular_platform::{
            FlutterTextInputAlignment as Align, FlutterTextInputStyle,
            FlutterTextInputWeight as Weight,
        };
        let node = self.renders.get(self.render_id(id)?.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let layout = node.field_layout()?;
        let style = &field.style;
        let weight = |number: u16| {
            [
                Weight::W100,
                Weight::W200,
                Weight::W300,
                Weight::W400,
                Weight::W500,
                Weight::W600,
                Weight::W700,
                Weight::W800,
                Weight::W900,
            ][usize::from((number / 100).clamp(1, 9) - 1)]
        };
        Some(FlutterTextInputStyle {
            font_family: style
                .has_explicit_family
                .then(|| style.family.name().into()),
            font_size: field.input_font_size.map(f64::from),
            font_weight: style.has_explicit_weight.then(|| weight(style.weight.0)),
            text_direction: field.text_direction,
            text_align: match field.text_align {
                TextAlign::Left => Align::Left,
                TextAlign::Right => Align::Right,
                TextAlign::Center => Align::Center,
                TextAlign::Justify => Align::Justify,
                TextAlign::Start => Align::Start,
                TextAlign::End => Align::End,
            },
            letter_spacing: style
                .has_explicit_letter_spacing
                .then_some(f64::from(style.letter_spacing)),
            word_spacing: style.word_spacing.map(f64::from),
            line_height: Some(f64::from(layout.metrics().line_height)),
        })
    }

    /// Identity and committed content revision of the same model read by
    /// `text_field_ime_snapshot`. Range changes can reuse the native text
    /// buffer but must still read the current selection and composition.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_content_stamp(&self, id: ElementId) -> Option<(u64, u64)> {
        let WidgetKind::TextField(spec) = self.elements.get(id.0)?.widget.kind() else {
            return None;
        };
        Some((
            spec.controller.editing_identity(),
            spec.controller.revisions().0,
        ))
    }

    /// Whether the field's committed value is exactly this text, selection
    /// and composing range. A host that kept the last snapshot uses this to
    /// see that nothing changed without taking another copy of the text.
    #[must_use]
    pub fn text_field_value_matches(
        &self,
        id: ElementId,
        text: &str,
        selection: TextSelection,
        composing: Option<incular_text::TextRange>,
    ) -> bool {
        self.elements.get(id.0).is_some_and(|element| {
            let WidgetKind::TextField(spec) = element.widget.kind() else {
                return false;
            };
            spec.controller.with_value(|value| {
                value.selection == selection && value.composing == composing && value.text == text
            })
        })
    }

    /// The selection handles of a text field, when it has a handles builder.
    #[must_use]
    pub fn text_field_selection_handles(
        &self,
        id: ElementId,
    ) -> Option<Rc<crate::text_selection_handles::TextSelectionHandlesState>> {
        match self.elements.get(id.0)?.widget.kind() {
            WidgetKind::TextField(spec) => spec.selection_handles.clone(),
            _ => None,
        }
    }

    /// An explicit visibility override for the field's selection handles.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_selection_handles_visibility(&self, id: ElementId) -> Option<bool> {
        match self.elements.get(id.0)?.widget.kind() {
            WidgetKind::TextField(spec) => spec.show_selection_handles,
            _ => None,
        }
    }

    /// Returns a laid-out editable's selection endpoints in local
    /// coordinates (Flutter `getEndpointsForSelection`). The selection uses
    /// UTF-8 byte offsets. A caret or zero-width range gives one point with
    /// no direction; visible selection boxes give two directional edges.
    #[must_use]
    pub fn editable_selection_endpoints(
        &self,
        id: ElementId,
        selection: TextSelection,
        affinity: incular_text::TextAffinity,
    ) -> Option<Vec<TextSelectionPoint>> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let empty = (field.controller.is_char_boundary(selection.start())
            && field.controller.is_char_boundary(selection.end()))
        .then_some(field.controller.text_len() == 0)?;
        let layout = node.field_layout()?;
        let state = node.text_field_state()?;
        let scroll = field.scroll_offset(state.scroll_x, state.scroll_y);
        let padding = field.content_padding;
        let preferred_height = layout.metrics().line_height;
        let top = text_field_content_top(field, node.size.height, preferred_height, padding);
        let local = Offset::new(padding.left - scroll.x, top - scroll.y);
        if !selection.is_collapsed() && field.controller.preedit().is_none() {
            let mask = field.obscure_text.then_some(field.obscuring_character);
            let start =
                text_field_display_offset(&field.controller, selection.start(), mask, &layout);
            let end = text_field_display_offset(&field.controller, selection.end(), mask, &layout);
            let width = layout
                .metrics()
                .size
                .width
                .max((node.size.width - padding.horizontal()).max(0.));
            let edge = |first| {
                let (x, bottom, _, direction) = editor_selection_edge(&layout, start, end, first)?;
                Some(TextSelectionPoint::new(
                    local + Offset::new(x.clamp(0., width), bottom),
                    Some(direction),
                ))
            };
            if let (Some(start), Some(end)) = (edge(true), edge(false)) {
                return Some(vec![start, end]);
            }
        }
        let (x, y, _) =
            text_field_caret_geometry(&layout, selection.extent, affinity, empty, field);
        Some(vec![TextSelectionPoint::new(
            local + Offset::new(x, y + preferred_height),
            None,
        )])
    }

    /// The handles of a field's selection at its current layout (Flutter
    /// `TextSelectionOverlay` endpoints): one collapsed handle on the caret,
    /// or a start and an end handle on a range. `None` until the field is
    /// laid out.
    #[must_use]
    pub fn text_field_selection_handle_geometry(
        &self,
        id: ElementId,
    ) -> Option<crate::TextSelectionHandles> {
        self.text_field_selection_handle_geometry_with_field_direction(
            id,
            incular_config::TargetPlatform::current() == incular_config::TargetPlatform::Ios,
        )
    }

    /// iOS chooses artwork from the field direction; the actual endpoint
    /// directions and anchors still come from the shaped selection.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_selection_handle_geometry_with_field_direction(
        &self,
        id: ElementId,
        use_field_direction: bool,
    ) -> Option<crate::TextSelectionHandles> {
        use crate::{TextSelectionHandle, TextSelectionHandles};
        use incular_config::TextDirection;

        let snapshot = self.text_field_input_geometry(id)?;
        let selection = snapshot.selection;
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let field_direction = field.text_direction;
        let caret = snapshot.caret_rect;
        let fallback = || {
            let projected_endpoint = || {
                if !self.has_projective_paint_ancestor(render, true) {
                    return None;
                }
                let endpoints = self.editable_selection_endpoints(
                    id,
                    TextSelection::collapsed(selection.extent),
                    field.controller.caret_affinity(),
                )?;
                let local = endpoints.first()?.point;
                let line_height = node.field_layout()?.metrics().line_height;
                self.text_handle_world_geometry(render, local, line_height)
            };
            // A caret's projected rectangle is a conservative bound. Its
            // left and bottom edges can come from different corners, so
            // the bottom-left of that rectangle is not the handle tip.
            let (anchor, line_height) = projected_endpoint().unwrap_or((
                Offset::new(caret.origin.x, caret.origin.y + caret.size.height),
                caret.size.height,
            ));
            TextSelectionHandle {
                handle_type: SelectionHandleType::Collapsed,
                anchor,
                line_height,
                direction: field_direction,
            }
        };
        if selection.is_collapsed() {
            return Some(TextSelectionHandles {
                start: fallback(),
                end: None,
            });
        }

        let layout = node.field_layout()?;
        let state = node.text_field_state()?;
        let scroll = field.scroll_offset(state.scroll_x, state.scroll_y);
        let padding = field.content_padding;
        let top = text_field_content_top(
            field,
            node.size.height,
            layout.metrics().line_height,
            padding,
        );
        let width = layout
            .metrics()
            .size
            .width
            .max((node.size.width - padding.horizontal()).max(0.));
        let mask = field.obscure_text.then_some(field.obscuring_character);
        let start = text_field_display_offset(&field.controller, selection.start(), mask, &layout);
        let end = text_field_display_offset(&field.controller, selection.end(), mask, &layout);
        let has_preedit = field.controller.preedit().is_some();
        let geometry = |first| -> Option<TextSelectionHandle> {
            if has_preedit {
                return None;
            }
            let (x, bottom, height, direction) = editor_selection_edge(&layout, start, end, first)?;
            let anchor = Offset::new(
                x.clamp(0., width) + padding.left - scroll.x,
                bottom + top - scroll.y,
            );
            let (anchor, line_height) = self.text_handle_world_geometry(render, anchor, height)?;
            Some(TextSelectionHandle {
                handle_type: SelectionHandleType::Collapsed,
                anchor,
                line_height,
                direction,
            })
        };
        let (mut start, mut end) = if let Some(start) = geometry(true) {
            (start, geometry(false).unwrap_or_else(fallback))
        } else {
            let caret = fallback();
            (caret, caret)
        };
        let art_direction = |point: TextSelectionHandle| {
            if use_field_direction {
                field_direction
            } else {
                point.direction
            }
        };
        start.handle_type = match art_direction(start) {
            TextDirection::Ltr => SelectionHandleType::Left,
            TextDirection::Rtl => SelectionHandleType::Right,
        };
        end.handle_type = match art_direction(end) {
            TextDirection::Ltr => SelectionHandleType::Right,
            TextDirection::Rtl => SelectionHandleType::Left,
        };
        Some(TextSelectionHandles {
            start,
            end: Some(end),
        })
    }

    /// Local viewport visibility and clipped leader positions of the
    /// selection handles. Flutter tests the caret's top-left, while
    /// the layer leader sits on the lower selection endpoint.
    #[must_use]
    pub fn text_field_selection_handle_viewport(
        &self,
        id: ElementId,
        use_field_direction: bool,
    ) -> Option<crate::TextSelectionHandleViewport> {
        let mut handles = self
            .text_field_selection_handle_geometry_with_field_direction(id, use_field_direction)?;
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let size = node.size;
        let selection = field.controller.selection_if_set();
        let affinity = field.controller.caret_affinity();
        let in_viewport = |offset| {
            // RenderEditable intentionally allows half a logical pixel
            // of floating-point disagreement at the viewport boundary.
            self.text_field_local_offset_rect_with(id, offset, affinity, EditableCaret::Visual)
                .is_some_and(|(_, caret)| {
                    let point = caret.origin;
                    point.x >= -0.5
                        && point.x < size.width + 0.5
                        && point.y >= -0.5
                        && point.y < size.height + 0.5
                })
        };
        let world = self.render_world_transform(render);
        let projection = self
            .has_projective_paint_ancestor(render, true)
            .then(|| self.render_world_paint_matrix_with_wheel_projection(render, true));
        let clamp = |handle: &mut crate::TextSelectionHandle| {
            if let Some(matrix) = projection {
                use incular_core::Point64;
                let tip = Point64::new(f64::from(handle.anchor.x), f64::from(handle.anchor.y));
                if let Some(local) = matrix.unproject_xy_plane(tip) {
                    let clamped = matrix.transform_point(Point64::new(
                        local.x.clamp(0., f64::from(size.width)),
                        local.y.clamp(0., f64::from(size.height)),
                    ));
                    let world = Offset::new(clamped.x as f32, clamped.y as f32);
                    if world.x.is_finite() && world.y.is_finite() {
                        handle.anchor = world;
                    }
                }
            } else if let Some(anchor) = world.inverse_transform_point(handle.anchor) {
                handle.anchor = world.transform_point(Offset::new(
                    anchor.x.clamp(0., size.width),
                    anchor.y.clamp(0., size.height),
                ));
            }
        };
        clamp(&mut handles.start);
        if let Some(end) = &mut handles.end {
            clamp(end);
        }
        Some(crate::TextSelectionHandleViewport {
            handles,
            start_in_viewport: selection.is_some_and(|range| in_viewport(range.start())),
            end_in_viewport: selection.is_some_and(|range| in_viewport(range.end())),
        })
    }

    /// The global logical rectangle targeted by the platform text menu.
    /// A collapsed selection has zero width. A selection crossing lines
    /// uses the whole editor width rather than just the selected glyphs.
    #[must_use]
    pub fn editable_selection_menu_rect(&self, id: ElementId) -> Option<Rect> {
        self.editable_selection_menu_geometry(id)
            .map(|(selection, _)| selection)
    }

    /// Geometry for a selection-invoked toolbar, separate from a
    /// secondary-click toolbar at the pointer location.
    #[doc(hidden)]
    #[must_use]
    pub fn editable_selection_toolbar_anchors(
        &self,
        id: ElementId,
    ) -> Option<crate::TextSelectionToolbarAnchors> {
        let (selection, editor) = self.editable_selection_menu_geometry(id)?;
        if selection == Rect::default() {
            return Some(crate::TextSelectionToolbarAnchors::at(Offset::ZERO));
        }
        let x = selection.origin.x + selection.size.width / 2.;
        let clamped_y = |y: f32| y.clamp(editor.origin.y, editor.origin.y + editor.size.height);
        Some(crate::TextSelectionToolbarAnchors {
            primary_anchor: Offset::new(x, clamped_y(selection.origin.y)),
            secondary_anchor: Some(Offset::new(
                x,
                clamped_y(selection.origin.y + selection.size.height),
            )),
        })
    }

    fn editable_selection_menu_geometry(&self, id: ElementId) -> Option<(Rect, Rect)> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let preferred_height = node.field_layout()?.metrics().line_height;
        let (selection, edge_clusters) = field.controller.with_value(|value| {
            let selection = value.selection;
            let range = selection.range();
            let clusters = value
                .text
                .get(range.as_range())
                .filter(|s| !s.is_empty())
                .map(|_| {
                    (
                        TextRange::new(
                            range.start,
                            TextBoundaryKind::Character.move_beyond(&value.text, range.start, true),
                        ),
                        TextRange::new(
                            TextBoundaryKind::Character.move_beyond(&value.text, range.end, false),
                            range.end,
                        ),
                    )
                });
            (selection, clusters)
        });
        let glyph_height = |range| {
            self.editable_composing_rect(id, range)
                .map_or(preferred_height, |rect| rect.size.height)
        };
        let (start_height, end_height) = edge_clusters
            .map_or((preferred_height, preferred_height), |(start, end)| {
                (glyph_height(start), glyph_height(end))
            });
        let endpoints =
            self.editable_selection_endpoints(id, selection, field.controller.caret_affinity())?;
        let (first, last) = (endpoints.first()?.point, endpoints.last()?.point);

        // Flutter projects the two opposite editor corners, then uses
        // untransformed text offsets relative to that region for menus.
        // Unlike selection handles, these anchors don't follow the
        // projection of each glyph endpoint.
        let corner = Offset::new(node.size.width, node.size.height);
        let (a, b) = if self.has_projective_paint_ancestor(render, true) {
            let matrix = self.render_world_paint_matrix_with_wheel_projection(render, true);
            let project = |point: Offset| {
                let point = matrix.transform_point(incular_core::Point64::new(
                    f64::from(point.x),
                    f64::from(point.y),
                ));
                Offset::new(point.x as f32, point.y as f32)
            };
            (project(Offset::ZERO), project(corner))
        } else {
            let world = self.render_world_transform(render);
            (
                world.transform_point(Offset::ZERO),
                world.transform_point(corner),
            )
        };
        if [a.x, a.y, b.x, b.y]
            .into_iter()
            .any(|value| !value.is_finite())
        {
            return Some((Rect::default(), Rect::default()));
        }
        let editor = Rect::from_origin_size(
            Offset::new(a.x.min(b.x), a.y.min(b.y)),
            Size::maybe_new((a.x - b.x).abs(), (a.y - b.y).abs())?,
        );
        let left = a.x.min(b.x);
        let top = a.y.min(b.y);
        let crosses_lines = last.y - first.y > end_height / 2.;
        let (left, right) = if crosses_lines {
            (left, a.x.max(b.x))
        } else {
            (left + first.x.min(last.x), left + first.x.max(last.x))
        };
        let rect_top = top + first.y - start_height;
        let rect_bottom = top + last.y;
        let selection = Rect::from_origin_size(
            Offset::new(left, rect_top),
            Size::maybe_new(right - left, rect_bottom - rect_top)?,
        );
        Some((selection, editor))
    }

    /// Checks the selection against the editable viewport, any ancestor
    /// viewports, and the part of the view not covered by system insets.
    #[doc(hidden)]
    #[must_use]
    pub fn editable_toolbar_selection_is_visible(&self, id: ElementId) -> bool {
        let visible = (|| {
            let render = self.render_id(id)?;
            let field = self.element_bounds(id)?;
            let mut selection = self.editable_selection_menu_rect(id)?;
            if selection.size.width == 0. {
                // A collapsed caret is a line in the menu geometry, but
                // it still has one pixel of visible coverage.
                selection.size.width = 1.;
            }
            let handles = self.text_field_selection_handle_geometry(id)?;
            let local_endpoint_visible = |handle: crate::TextSelectionHandle| {
                field.contains(handle.anchor)
                    || field.contains(handle.anchor - Offset::new(0., handle.line_height * 0.5))
            };
            if !local_endpoint_visible(handles.start)
                && !handles.end.is_some_and(local_endpoint_visible)
            {
                return Some(false);
            }

            let environment = &self.environment;
            let size = if environment.viewport.width > 0. && environment.viewport.height > 0. {
                environment.viewport
            } else {
                self.root_layout_size()?
            };
            let safe = environment.safe_insets;
            let drawable = Rect::from_origin_size(
                Offset::new(safe.left, safe.top),
                Size::maybe_new(
                    size.width - safe.horizontal(),
                    size.height - safe.vertical() - environment.view_insets.bottom,
                )?,
            );
            let mut clip = field.intersection(drawable)?;
            let mut ancestor = self.renders.get(render.0)?.parent;
            while let Some(id) = ancestor {
                let parent = self.renders.get(id.0)?;
                if matches!(
                    parent.object.kind(),
                    RenderKind::Scroll { .. }
                        | RenderKind::SliverViewport { .. }
                        | RenderKind::ListWheelScrollView { .. }
                        | RenderKind::ListWheelViewport { .. }
                        | RenderKind::TwoDimensionalScrollView { .. }
                        | RenderKind::TwoDimensionalViewport { .. }
                ) {
                    let local = Rect::from_origin_size(Offset::ZERO, parent.size);
                    let bounds = self
                        .render_world_transform(id)
                        .try_transform_rect_bbox(local)?;
                    clip = clip.intersection(bounds)?;
                }
                ancestor = parent.parent;
            }
            Some(clip.size.width > 0. && clip.size.height > 0. && clip.intersects(selection))
        })();
        visible.unwrap_or(false)
    }

    /// The one-pixel caret position marker in global coordinates, used for
    /// selection handles and position-to-point interaction. To obtain the
    /// full painted caret, use [Self::editable_local_caret_rect].
    pub fn text_field_offset_rect(
        &self,
        id: ElementId,
        offset: usize,
        affinity: incular_text::TextAffinity,
    ) -> Option<Rect> {
        self.text_field_offset_rect_with(id, offset, affinity, EditableCaret::Visual)
    }

    /// The painted caret rectangle in local coordinates, including its
    /// configured width, height, and the editor's current scroll. The byte
    /// offset and affinity identify a position in the last laid-out text.
    /// Unlike a selection marker, this reports the caret's real thickness.
    #[must_use]
    pub fn editable_local_caret_rect(
        &self,
        id: ElementId,
        offset: usize,
        affinity: incular_text::TextAffinity,
    ) -> Option<Rect> {
        self.text_field_local_offset_rect_with(id, offset, affinity, EditableCaret::ImeAnchor)
            .map(|(_, rect)| rect)
    }

    fn text_field_offset_rect_with(
        &self,
        id: ElementId,
        offset: usize,
        affinity: incular_text::TextAffinity,
        mode: EditableCaret,
    ) -> Option<Rect> {
        let (render, rect) = self.text_field_local_offset_rect_with(id, offset, affinity, mode)?;
        Some(if self.has_projective_paint_ancestor(render, true) {
            let matrix = self.render_world_paint_matrix_with_wheel_projection(render, true);
            super::layout::project_paint_matrix_rect(matrix, rect)
        } else {
            self.render_world_transform(render)
                .transform_rect_bbox(rect)
        })
    }

    fn text_field_local_offset_rect_with(
        &self,
        id: ElementId,
        offset: usize,
        affinity: incular_text::TextAffinity,
        mode: EditableCaret,
    ) -> Option<(RenderObjectId, Rect)> {
        let element = self.elements.get(id.0)?;
        let WidgetKind::TextField(spec) = element.widget.kind() else {
            return None;
        };
        let text_is_empty = spec.controller.text_len() == 0;
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let layout = node.field_layout()?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let state = self.text_field_state_live(render);
        let scroll = field.scroll_offset(state.scroll_x, state.scroll_y);
        let origin = match mode {
            EditableCaret::Visual => CaretOrigin::Logical,
            EditableCaret::ImeAnchor => CaretOrigin::Painted,
        };
        let (x, y, height) = text_field_caret_geometry_with_origin(
            &layout,
            offset,
            affinity,
            text_is_empty,
            field,
            origin,
        );
        let top = text_field_content_top(
            field,
            node.size.height,
            layout.metrics().line_height,
            field.content_padding,
        );
        let local = Offset::new(
            editable_caret_x(field, node.size.width, x) - scroll.x + field.content_padding.left,
            y - scroll.y + top,
        );
        let rect = match mode {
            EditableCaret::Visual => Rect::from_origin_size(local, Size::new(1., height.max(1.))),
            EditableCaret::ImeAnchor => {
                editable_cursor_rect(field, local, height, self.editable_apple_view(render))
            }
        };
        Some((render, rect))
    }

    fn editable_local_selection_extent_rect(
        &self,
        id: ElementId,
        selection: TextSelection,
    ) -> Option<Rect> {
        if selection.is_collapsed() {
            return None;
        }
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        // Platform preedit replaces the committed selection in the shaped
        // text, so it no longer owns a box there.
        if field.controller.preedit().is_some() {
            return None;
        }
        let layout = node.field_layout()?;
        let state = self.text_field_state_live(render);
        let scroll = field.scroll_offset(state.scroll_x, state.scroll_y);
        let mask = field.obscure_text.then_some(field.obscuring_character);
        let start = text_field_display_offset(&field.controller, selection.start(), mask, &layout);
        let end = text_field_display_offset(&field.controller, selection.end(), mask, &layout);
        if start >= end {
            return None;
        }
        let range = TextRange::new(start, end);
        let lines = layout.line_for_offset(start)..=layout.line_for_offset(end - 1);
        let forward = selection.base < selection.extent;
        let box_on_line = |index| selection_box_on_line(layout.get_line(index)?, range, forward);
        let rect = if forward {
            lines.rev().find_map(box_on_line)
        } else {
            lines.into_iter().find_map(box_on_line)
        }?;
        let padding = field.content_padding;
        let top = text_field_content_top(
            field,
            node.size.height,
            layout.metrics().line_height,
            padding,
        );
        Some(Rect::from_origin_size(
            rect.origin + Offset::new(padding.left - scroll.x, top - scroll.y),
            rect.size,
        ))
    }

    /// Returns the local bounds of the shaped text in a composing range.
    ///
    /// The range indexes the displayed, unmasked UTF-8 text (including
    /// preedit, if any). It includes complete shaped glyphs and zero-width
    /// hard breaks. Invalid or collapsed ranges have no bounds. The result
    /// includes content and scroll offsets without clipping to the viewport.
    #[must_use]
    pub fn editable_composing_rect(&self, id: ElementId, range: TextRange) -> Option<Rect> {
        if range.is_empty() {
            return None;
        }
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let layout = node.field_layout()?;
        let state = node.text_field_state()?;
        let scroll = field.scroll_offset(state.scroll_x, state.scroll_y);
        if node.dirty.contains(DirtyFlags::LAYOUT)
            || field.controller.revisions() != (state.content_revision, state.visual_revision)
        {
            return None;
        }
        let rect = with_text_field_display(&field.controller, "", None, |text| {
            if !range.is_valid_for(text) {
                return None;
            }
            if !field.obscure_text {
                return composing_text_bounds(&layout, range, text);
            }
            let bytes_per_mask = field.obscuring_character.len_utf8();
            let start = utf16_units(&text[..range.start]);
            let end = start + utf16_units(&text[range.as_range()]);
            // The displayed mask has no hard line breaks.
            let range = TextRange::new(start * bytes_per_mask, end * bytes_per_mask);
            composing_text_bounds(&layout, range, "")
        })?;
        let padding = field.content_padding;
        let top = text_field_content_top(
            field,
            node.size.height,
            layout.metrics().line_height,
            padding,
        );
        Some(Rect::from_origin_size(
            rect.origin + Offset::new(padding.left - scroll.x, top - scroll.y),
            rect.size,
        ))
    }

    /// Changes a temporary Scribble layout slot without modifying controller
    /// text, selection, semantics or undo state. Its distance from the end is
    /// stored in UTF-16, like the attached platform text client.
    #[doc(hidden)]
    pub fn set_editable_handwriting_placeholder(&mut self, id: ElementId, insert: bool) -> bool {
        let Some(render) = self.render_id(id) else {
            return false;
        };
        let anchor = if insert {
            if !self.flutter_handwriting_eligible(id) {
                return false;
            }
            let Some(controller) = self.text_controller(id) else {
                return false;
            };
            let Some(selection) = controller.selection_if_set() else {
                return false;
            };
            let Some(trailing) = controller.with_value(|value| {
                value
                    .text
                    .get(selection.end()..)
                    .map(|suffix| suffix.encode_utf16().count())
            }) else {
                return false;
            };
            Some(trailing)
        } else {
            None
        };
        let Some(state) = self
            .renders
            .get_mut(render.0)
            .and_then(|node| node.text_field_state_mut())
        else {
            return false;
        };
        if state.handwriting_placeholder_from_end == anchor {
            return false;
        }
        state.handwriting_placeholder_from_end = anchor;
        self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
        true
    }

    #[doc(hidden)]
    #[must_use]
    pub fn editable_handwriting_placeholder_boxes(
        &self,
        id: ElementId,
    ) -> Option<&[incular_text::TextPlaceholderBox]> {
        let render = self.render_id(id)?;
        let node = self.renders.get(render.0)?;
        let layout = node.text_field_state()?.text.layout.as_ref()?;
        Some(&layout.placeholders)
    }

    /// Whether the mounted editor can start a platform handwriting session.
    #[doc(hidden)]
    #[must_use]
    pub fn flutter_handwriting_eligible(&self, id: ElementId) -> bool {
        self.elements.get(id.0).is_some_and(|element| {
            matches!(element.widget.kind(), WidgetKind::TextField(spec)
                if spec.enabled && !spec.read_only && spec.stylus_handwriting_enabled)
        })
    }

    /// Responds to the host's view-local handwriting target query. A field
    /// covered by another hit target is not eligible, even when its bounds
    /// intersect the query.
    #[doc(hidden)]
    #[must_use]
    pub fn flutter_handwriting_targets(&self, query: Rect) -> Vec<(String, Rect)> {
        self.text_field_elements()
            .filter(|&id| self.flutter_handwriting_eligible(id))
            .filter_map(|id| {
                let bounds = self.element_bounds(id)?;
                if bounds.size.width <= 0. || bounds.size.height <= 0. || !bounds.intersects(query)
                {
                    return None;
                }
                let common = bounds.intersection(query)?;
                let center =
                    common.origin + Offset::new(common.size.width * 0.5, common.size.height * 0.5);
                (self.text_field_at(center) == Some(id)).then(|| {
                    (
                        format!(
                            "incular-editable:{}:{}:{}",
                            self.tree_id,
                            id.0.index(),
                            id.0.generation()
                        ),
                        bounds,
                    )
                })
            })
            .collect()
    }

    /// Resolves a host target against its original mounted tree and arena
    /// generation, so a retired identifier cannot focus a replacement.
    #[doc(hidden)]
    #[must_use]
    pub fn flutter_handwriting_target(&self, wire_id: &str) -> Option<ElementId> {
        let mut parts = wire_id.strip_prefix("incular-editable:")?.split(':');
        let tree = parts.next()?.parse::<u64>().ok()?;
        let index = parts.next()?.parse::<u32>().ok()?;
        let generation = parts.next()?.parse::<u32>().ok()?;
        if tree != self.tree_id || parts.next().is_some() {
            return None;
        }
        let id = ElementId(incular_core::ArenaId::try_from_parts(index, generation)?);
        self.flutter_handwriting_eligible(id).then_some(id)
    }

    /// The visible grapheme bounds for the optional Flutter handwriting host.
    /// Positions are UTF-16 starts in the laid-out display text. The
    /// rectangles are editor-local and retain their shaped direction.
    #[doc(hidden)]
    #[must_use]
    pub fn flutter_handwriting_rects(
        &self,
        id: ElementId,
    ) -> Option<Rc<[incular_platform::FlutterSelectionRect]>> {
        use crate::render_object::HandwritingGeometry;

        let element = self.elements.get(id.0)?;
        let WidgetKind::TextField(spec) = element.widget.kind() else {
            return None;
        };
        if !spec.stylus_handwriting_enabled {
            return None;
        }
        let node = self.renders.get(self.render_id(id)?.0)?;
        let RenderKind::TextField(field) = node.object.kind() else {
            return None;
        };
        let layout = node.field_layout()?;
        let state = node.text_field_state()?;
        if node.dirty.contains(DirtyFlags::LAYOUT)
            || field.controller.revisions() != (state.content_revision, state.visual_revision)
        {
            return None;
        }
        let scroll = field.scroll_offset(state.scroll_x, state.scroll_y);
        let top = text_field_content_top(
            field,
            node.size.height,
            layout.metrics().line_height,
            field.content_padding,
        );
        let paint_offset = Offset::new(field.content_padding.left - scroll.x, top - scroll.y);
        let box_style = (field.selection_height_style, field.selection_width_style);
        let mut cache = state.handwriting_geometry.borrow_mut();
        if let Some(cached) = cache.as_deref()
            && cached.layout.same_layout(&layout)
            && cached.paint_offset == paint_offset
            && cached.size == node.size
            && cached.box_style == box_style
        {
            return Some(cached.rects.clone());
        }

        let mask = field.obscure_text.then_some(field.obscuring_character);
        let rects = with_text_field_display(&field.controller, "", mask, |text| {
            let mut rects = Vec::new();
            let mut boundaries = GraphemeClusterSegmenter::new().segment_str(text);
            let mut start = boundaries.next().unwrap_or(0);
            let mut position = 0;
            for end in boundaries {
                let range = TextRange::new(start, end);
                if let Some(glyph) = layout
                    .boxes_for_selection(range, box_style.0, box_style.1)
                    .into_iter()
                    .next()
                {
                    let origin = glyph.rect.origin + paint_offset;
                    let size = glyph.rect.size;
                    if node.size.height <= origin.y {
                        break;
                    }
                    if origin.x + size.width >= 0.
                        && origin.x <= node.size.width
                        && origin.y + size.height >= 0.
                    {
                        rects.push(incular_platform::FlutterSelectionRect {
                            position,
                            bounds: Rect::from_origin_size(origin, size),
                            direction: glyph.direction,
                        });
                    }
                }
                position += text[start..end].encode_utf16().count();
                start = end;
            }
            Rc::from(rects)
        });
        *cache = Some(Box::new(HandwritingGeometry {
            layout,
            paint_offset,
            size: node.size,
            box_style,
            rects: Rc::clone(&rects),
        }));
        Some(rects)
    }

    fn text_field_input_snapshot_with(
        &self,
        id: ElementId,
        with_text: bool,
        caret: EditableCaret,
    ) -> Option<TextFieldInputSnapshot> {
        let element = self.elements.get(id.0)?;
        let WidgetKind::TextField(spec) = element.widget.kind() else {
            return None;
        };
        let (text, selection, composing) = spec.controller.with_value(|value| {
            let text: std::sync::Arc<str> = if with_text {
                std::sync::Arc::from(value.text.as_str())
            } else {
                std::sync::Arc::default()
            };
            (text, value.selection, value.composing)
        });
        let bounds = self.element_bounds(id).unwrap_or_default();
        let (offset, affinity) = match caret {
            EditableCaret::Visual => (selection.extent, spec.controller.caret_affinity()),
            EditableCaret::ImeAnchor => (
                selection.range().start,
                incular_text::TextAffinity::Downstream,
            ),
        };
        let caret_rect = self
            .text_field_offset_rect_with(id, offset, affinity, caret)
            .unwrap_or(bounds);
        Some(TextFieldInputSnapshot {
            client_id: (u64::from(id.0.generation()) << 32) | u64::from(id.0.index()),
            text,
            selection,
            composing,
            multiline: spec.multiline,
            enabled: spec.enabled,
            read_only: spec.read_only,
            obscure_text: spec.obscure_text,
            input_type: self.editable_input_type(element, spec),
            input_action: element
                .widget
                .semantic_properties()
                .text_input_action
                .unwrap_or_default(),
            traits: incular_platform::TextInputTraits {
                autocorrect: spec.autocorrect_for(self.editable_target_platform),
                ..spec.traits.clone()
            },
            bounds,
            caret_rect,
        })
    }
    /// Changes the window's keyboard convention without replacing editable
    /// state. Explicit keyboard types are never inferred again.
    #[doc(hidden)]
    pub fn set_text_keyboard_platform(
        &mut self,
        platform: incular_platform::autofill::AutofillKeyboardPlatform,
    ) -> bool {
        if self.text_keyboard_platform == platform {
            return false;
        }
        self.text_keyboard_platform = platform;
        let affected: Vec<_> = self
            .elements
            .iter()
            .filter_map(|(_, element)| {
                let WidgetKind::TextField(spec) = element.widget.kind() else {
                    return None;
                };
                (element
                    .widget
                    .semantic_properties()
                    .text_input_type
                    .is_none()
                    && spec
                        .traits
                        .autofill_hints
                        .as_ref()
                        .is_some_and(|hints| !hints.is_empty()))
                .then_some(element.render)
            })
            .collect();
        for render in affected {
            self.mark_render_semantics(render, SemanticsDirty::Node);
        }
        true
    }

    pub(super) fn editable_input_type(
        &self,
        element: &Element,
        spec: &TextFieldSpec,
    ) -> TextInputTypeHint {
        use incular_platform::autofill::infer_autofill_keyboard;
        element
            .widget
            .semantic_properties()
            .text_input_type
            .unwrap_or_else(|| {
                let first_hint = spec
                    .traits
                    .autofill_hints
                    .as_ref()
                    .and_then(|hints| hints.first())
                    .map(String::as_str);
                infer_autofill_keyboard(self.text_keyboard_platform, first_hint, spec.multiline)
            })
    }

    /// Dispatches a validated private input-method message to a retained editor.
    #[doc(hidden)]
    pub fn dispatch_app_private_command(
        &self,
        target: ElementId,
        action: &str,
        data: &serde_json::Map<String, serde_json::Value>,
        mut report: impl FnMut(TextEditingCallbackError),
    ) {
        let Some(element) = self.elements.get(target.0) else {
            return;
        };
        let WidgetKind::TextField(spec) = element.widget.kind() else {
            return;
        };
        if let Some(callback) = &spec.on_app_private_command {
            run_editing_callback(
                TextEditingCallback::AppPrivateCommand,
                || callback(action, data),
                &mut report,
            );
        }
    }

    /// Whether the mounted editor delegates its own pointer gestures.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_renderer_ignores_pointer(&self, target: ElementId) -> bool {
        self.elements.get(target.0).is_some_and(|element| {
            matches!(
                element.widget.kind(),
                WidgetKind::TextField(spec) if spec.renderer_ignores_pointer
            )
        })
    }

    /// Whether the caller opts this editor into higher-level platform taps.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_uses_platform_tap_selection(&self, target: ElementId) -> bool {
        self.elements.get(target.0).is_some_and(|element| {
            matches!(element.widget.kind(), WidgetKind::TextField(spec)
                if spec.platform_tap_selection
                    || (spec.has_selection_gesture_builder && spec.renderer_ignores_pointer))
        })
    }

    pub(super) fn text_field_has_force_selection(&self, target: ElementId) -> bool {
        self.elements.get(target.0).is_some_and(|element| {
            matches!(element.widget.kind(), WidgetKind::TextField(spec)
                if spec.selection_force_press_enabled && spec.traits.enable_interactive_selection
                    && !(spec.read_only && spec.obscure_text))
        }) && self.can_request_focus(target)
    }

    /// Whether the standard editor selection builder is installed.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_has_selection_gesture_builder(&self, target: ElementId) -> bool {
        self.elements.get(target.0).is_some_and(|element| {
            matches!(element.widget.kind(), WidgetKind::TextField(spec)
                if spec.has_selection_gesture_builder)
        })
    }

    /// Whether the builder delegate suppresses pointer selection.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_builder_disables_selection(&self, target: ElementId) -> bool {
        self.elements.get(target.0).is_some_and(|element| {
            matches!(element.widget.kind(), WidgetKind::TextField(spec)
                if spec.has_selection_gesture_builder && !spec.selection_gesture_builder_enabled)
        })
    }

    /// Whether a mounted editor listens to user selection changes.
    #[doc(hidden)]
    #[must_use]
    pub fn observes_text_selection_changes(&self, target: ElementId) -> bool {
        self.elements.get(target.0).is_some_and(|element| {
            matches!(
                element.widget.kind(),
                WidgetKind::TextField(spec) if spec.edit_selection_changed.is_some()
            )
        })
    }

    /// Reports a user selection to the currently mounted editor callback.
    #[doc(hidden)]
    pub fn dispatch_text_selection_changed(
        &self,
        target: ElementId,
        selection: TextSelection,
        cause: incular_text::SelectionChangedCause,
        mut report: impl FnMut(TextEditingCallbackError),
    ) {
        let Some(element) = self.elements.get(target.0) else {
            return;
        };
        let WidgetKind::TextField(spec) = element.widget.kind() else {
            return;
        };
        if let Some(callback) = &spec.edit_selection_changed {
            run_editing_callback(
                TextEditingCallback::SelectionChanged,
                || callback(selection, cause),
                &mut report,
            );
        }
    }

    /// Delivers rich IME content only when the mounted editor accepts its MIME type.
    #[doc(hidden)]
    pub fn dispatch_keyboard_content(
        &self,
        target: ElementId,
        content: incular_platform::KeyboardInsertedContent,
        mut report: impl FnMut(TextEditingCallbackError),
    ) -> bool {
        let Some(element) = self.elements.get(target.0) else {
            return false;
        };
        let WidgetKind::TextField(spec) = element.widget.kind() else {
            return false;
        };
        let Some(configuration) = &spec.content_insertion else {
            return false;
        };
        if !configuration
            .allowed_mime_types
            .contains(&content.mime_type)
        {
            return false;
        }
        run_editing_callback(
            TextEditingCallback::ContentInserted,
            || (configuration.on_content_inserted)(content),
            &mut report,
        );
        true
    }

    /// Completes editing in a field: `on_editing_complete` runs first, then
    /// `on_submit` with the committed text. Focus is owned by the caller.
    pub fn submit_text_field(&self, id: ElementId) -> bool {
        self.submit_text_field_with_errors(id, |error| {
            incular_core::FlutterError::report_unhandled(
                "incular-widgets",
                format!(
                    "Editable text callback {:?} failed: {}",
                    error.callback, error.message
                ),
            );
        })
    }

    /// Reports application callback failures without skipping the next
    /// callback or unwinding into the host's input loop.
    #[doc(hidden)]
    pub fn submit_text_field_with_errors(
        &self,
        id: ElementId,
        mut report: impl FnMut(TextEditingCallbackError),
    ) -> bool {
        let Some(element) = self.elements.get(id.0) else {
            return false;
        };
        let WidgetKind::TextField(spec) = element.widget.kind() else {
            return false;
        };
        if let Some(callback) = &spec.on_editing_complete {
            run_editing_callback(
                TextEditingCallback::EditingComplete,
                || callback(),
                &mut report,
            );
        }
        if let Some(callback) = &spec.on_submit {
            run_editing_callback(
                TextEditingCallback::Submitted,
                || callback(spec.controller.text()),
                &mut report,
            );
        }
        true
    }

    /// Whether the field sets `on_editing_complete`, which replaces the default
    /// focus release on a completion action.
    #[must_use]
    pub fn text_field_has_editing_complete(&self, id: ElementId) -> bool {
        self.elements.get(id.0).is_some_and(|element| {
            matches!(
                element.widget.kind(),
                WidgetKind::TextField(spec) if spec.on_editing_complete.is_some()
            )
        })
    }

    /// Whether completing this editor will invoke a submission callback.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_has_submit(&self, id: ElementId) -> bool {
        self.elements.get(id.0).is_some_and(|element| {
            matches!(
                element.widget.kind(),
                WidgetKind::TextField(spec) if spec.on_submit.is_some()
            )
        })
    }

    /// The text field whose own surface holds `id`. The field's toolbar mounts
    /// below the field but floats over the view, so a press on one of its
    /// buttons is not a press on the text.
    pub(super) fn text_field_ancestor(&self, mut id: ElementId) -> Option<ElementId> {
        loop {
            if self.is_text_field(id) {
                return Some(id);
            }
            if self.is_text_toolbar_surface(id) {
                return None;
            }
            id = self.parent(id)?;
        }
    }
}

const OBSCURE_MASK: &str = concat!(
    "••••••••••••••••",
    "••••••••••••••••",
    "••••••••••••••••",
    "••••••••••••••••",
);

fn utf16_units(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        text.encode_utf16().count()
    }
}

/// Translates a committed model byte offset to the displayed bullet byte
/// offset. Flutter shows one default bullet per UTF-16 code unit; the
/// portable editor and its shaping engine keep UTF-8 byte positions.
pub(super) fn text_field_display_offset(
    controller: &TextEditingController,
    byte: usize,
    mask: Option<char>,
    layout: &FieldLayout,
) -> usize {
    let Some(mask) = mask else {
        return byte;
    };
    let preedit = controller.preedit();
    if preedit.is_none()
        && let Some((units, _)) = controller.interior_flutter_caret()
        && controller.selection().extent == byte
    {
        return layout.display_byte_for_masked(units * mask.len_utf8());
    }
    let units = controller.with_value(|value| {
        let text = value.text.as_str();
        let byte = text.floor_char_boundary(byte.min(text.len()));
        if let Some(preedit) = preedit.as_deref() {
            let selected = value.selection.range();
            if byte > selected.start {
                let prefix = utf16_units(&text[..selected.start]);
                if byte < selected.end {
                    return prefix;
                }
                return prefix + utf16_units(preedit) + utf16_units(&text[selected.end..byte]);
            }
        }
        utf16_units(&text[..byte])
    });
    layout.display_byte_for_masked(units * mask.len_utf8())
}

fn source_byte_at_utf16(text: &str, unit: usize, affinity: incular_text::TextAffinity) -> usize {
    if text.is_ascii() {
        return unit.min(text.len());
    }
    let mut prefix = 0;
    for (byte, ch) in text.char_indices() {
        if prefix == unit {
            return byte;
        }
        prefix += ch.len_utf16();
        if unit < prefix {
            // Dart can put a caret inside a surrogate pair, but a Rust
            // String cannot. Resolve that hit to a valid scalar boundary.
            return match affinity {
                incular_text::TextAffinity::Upstream => byte,
                incular_text::TextAffinity::Downstream => byte + ch.len_utf8(),
            };
        }
    }
    text.len()
}

fn text_field_source_offset(
    controller: &TextEditingController,
    byte: usize,
    affinity: incular_text::TextAffinity,
    mask: Option<char>,
) -> usize {
    let Some(mask) = mask else {
        return byte.min(controller.text_len());
    };
    let preedit = controller.preedit();
    controller.with_value(|value| {
        let text = value.text.as_str();
        let mut unit = byte / mask.len_utf8();
        if let Some(preedit) = preedit.as_deref() {
            let selected = value.selection.range();
            let prefix = utf16_units(&text[..selected.start]);
            if unit > prefix {
                let replacement = utf16_units(preedit);
                if unit < prefix + replacement {
                    return selected.start;
                }
                unit = unit - replacement + utf16_units(&text[selected.start..selected.end]);
            }
        }
        source_byte_at_utf16(text, unit, affinity)
    })
}

fn with_obscured<R>(glyph: char, units: usize, f: impl FnOnce(&str) -> R) -> R {
    if glyph == '•' && units <= OBSCURE_MASK.len() / glyph.len_utf8() {
        return f(&OBSCURE_MASK[..units * glyph.len_utf8()]);
    }
    let mut bytes = [0; 4];
    f(&glyph.encode_utf8(&mut bytes).repeat(units))
}

/// Runs `f` with the text a field displays. The common case (no preedit,
/// no mask) borrows the controller's text or placeholder without copying.
pub(super) fn with_text_field_display<R>(
    controller: &TextEditingController,
    placeholder: &str,
    mask: Option<char>,
    f: impl FnOnce(&str) -> R,
) -> R {
    // Only the mask reaches shaping or paint. Position projection is
    // separate from text replacement, so native editing retains UTF-8
    // offsets even for supplementary characters.
    let preedit = controller.preedit();
    controller.with_value(|value| {
        if let Some(preedit) = preedit {
            let range = value.selection.range().as_range();
            if let Some(glyph) = mask {
                // The length is enough, so make no copy of the secret.
                let units = utf16_units(&value.text[..range.start])
                    + utf16_units(&preedit)
                    + utf16_units(&value.text[range.end..]);
                with_obscured(glyph, units, f)
            } else {
                let mut text = value.text.clone();
                text.replace_range(range, &preedit);
                f(&text)
            }
        } else if value.text.is_empty() {
            f(placeholder)
        } else if let Some(glyph) = mask {
            with_obscured(glyph, utf16_units(&value.text), f)
        } else {
            f(&value.text)
        }
    })
}

pub(super) fn valid_boundary(text: &str, offset: usize) -> usize {
    text.floor_char_boundary(offset)
}

/// Byte-to-x fallback for lines without shaped caret stops (genuinely
/// empty or stop-free lines). Shaped lines resolve through
/// `line_caret_x_for_affinity` first; this keeps the alignment offset
/// for the degenerate case only and never substitutes for bidi geometry.
pub(super) fn line_caret_x(line: incular_text::TextLineRef<'_>, byte: usize) -> f32 {
    if byte >= line.caret_end() {
        // Glyph x positions carry the alignment offset, so the end-of-line
        // edge must add it too; `width` alone is the unshifted advance.
        return line.offset() + line.width();
    }
    // The walk starts at the line offset for the same reason: stored glyph
    // edges are already shifted, and byte zero sits at the aligned start.
    let mut x = line.offset();
    for glyph in line.glyphs() {
        if glyph.cluster as usize >= byte {
            break;
        }
        x = (glyph.offset.x + glyph.advance).max(x);
    }
    x
}
pub(super) fn line_caret_x_for_affinity(
    layout: &dyn TextGeometry,
    line: usize,
    byte: usize,
    affinity: incular_text::TextAffinity,
) -> f32 {
    layout
        .line_caret_positions(line)
        .iter()
        .find(|position| position.offset == byte && position.affinity == affinity)
        .or_else(|| {
            layout
                .line_caret_positions(line)
                .iter()
                .find(|position| position.offset == byte)
        })
        .map_or_else(
            || {
                layout
                    .get_line(line)
                    .map_or(0.0, |line| line_caret_x(line, byte))
            },
            |position| position.x,
        )
}
/// X-to-byte fallback reached only when a line carries no caret stops
/// (empty lines). All shaped pointer mapping goes through
/// `caret_for_line_position`.
pub(super) fn caret_for_line_x(line: incular_text::TextLineRef<'_>, x: f32) -> usize {
    if x >= line.offset() + line.width() {
        return line.caret_end();
    }
    let mut best = 0usize;
    for glyph in line.glyphs() {
        let midpoint = glyph.offset.x + glyph.advance / 2.;
        if x < midpoint {
            return glyph.cluster as usize;
        }
        best = (glyph.cluster as usize).max(best);
    }
    best.max(line.start())
}
/// Flutter page movement steps until the traveled distance first reaches
/// the viewport height, or until it reaches the first/last laid-out line.
fn vertical_page_target(layout: &dyn TextGeometry, line: usize, height: f32, down: bool) -> usize {
    if height <= 0.0 {
        return line;
    }
    let start = layout.line(line).baseline();
    let last = layout.line_count() - 1;
    // Baselines are accumulated in f32 by the retained shaper. Avoid
    // stepping one extra line when a mathematically exact page boundary
    // rounded by a few representable values.
    let roundoff = f32::EPSILON * 4. * start.abs().max(height);
    if down {
        let target = start + height;
        let (mut low, mut high) = (line + 1, last + 1);
        while low < high {
            let mid = low + (high - low) / 2;
            if layout.line(mid).baseline() < target - roundoff {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        low.min(last)
    } else {
        let target = start - height;
        let (mut low, mut high) = (0, line);
        while low < high {
            let mid = low + (high - low) / 2;
            if layout.line(mid).baseline() <= target + roundoff {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        low.saturating_sub(1)
    }
}

pub(super) fn caret_for_line_position(
    layout: &dyn TextGeometry,
    line: usize,
    x: f32,
) -> (usize, incular_text::TextAffinity) {
    let Some(line_data) = layout.get_line(line) else {
        return (0, incular_text::TextAffinity::Downstream);
    };
    layout.closest_caret_for_line(line, x).map_or_else(
        || {
            (
                caret_for_line_x(line_data, x),
                incular_text::TextAffinity::Downstream,
            )
        },
        |position| (position.offset, position.affinity),
    )
}
/// Flutter's `_moveToTextBoundary` over `LineBoundary` in `layout` (see
/// [`WidgetTree::text_field_line_boundary`]).
pub(super) fn line_boundary(
    layout: &dyn TextGeometry,
    text: &str,
    offset: usize,
    affinity: incular_text::TextAffinity,
    forward: bool,
    continues_at_wrap: bool,
) -> Option<(usize, incular_text::TextAffinity)> {
    use incular_text::TextAffinity::{Downstream, Upstream};
    if layout.line_count() == 0 {
        return None;
    }
    let boundary = LineBoundary::new(layout);
    let bytes = text.as_bytes();
    let line_containing = |position: usize| {
        // Flutter's logical range excludes LF. A CRLF caret at the LF is
        // still on the previous logical line even if shaping excludes CR.
        let position = if position > 0 && bytes.get(position - 1..=position) == Some(b"\r\n") {
            position - 1
        } else {
            position
        };
        boundary
            .line_at(position as isize)
            .unwrap_or_else(|| layout.line(layout.line_for_offset(position)))
    };
    let logical_line_end = |line: incular_text::TextLineRef<'_>| {
        let end = line.caret_end();
        end + usize::from(
            bytes
                .get(end..)
                .is_some_and(|suffix| suffix.starts_with(b"\r\n")),
        )
    };
    // A soft wrap has two visual positions at one byte offset.
    // Query the previous scalar for upstream, not the start of the
    // following shaped line at the same offset.
    let leading = || {
        text[..offset.min(text.len())]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    };
    let mut affinity = affinity;
    if continues_at_wrap {
        let byte = |at: usize| bytes.get(at).copied();
        if forward {
            if affinity == Upstream
                && offset != text.len()
                && !matches!(byte(offset), Some(b'\n' | b'\r'))
                && offset == logical_line_end(line_containing(leading()))
            {
                affinity = Downstream;
            }
        } else if affinity == Downstream
            && offset != 0
            && byte(offset - 1) != Some(b'\n')
            && offset == line_containing(offset).start()
        {
            affinity = Upstream;
        }
    }
    let caret_offset = match affinity {
        Upstream if offset == 0 && !forward => return Some((0, Downstream)),
        Upstream => leading(),
        Downstream => offset,
    };
    let line = line_containing(caret_offset);
    Some(if forward {
        (logical_line_end(line), Upstream)
    } else {
        (line.start(), Downstream)
    })
}

/// The first line that ends at `byte` or beyond, or the last line.
pub(super) fn line_for_byte(layout: &dyn TextGeometry, byte: usize) -> usize {
    first_line(layout, |line| byte <= line.end()).min(layout.line_count().saturating_sub(1))
}
/// The first line that is `past` a source position, or the line count. Lines
/// follow the source, so once one is past the position the rest are too.
fn first_line(
    layout: &dyn TextGeometry,
    past: impl Fn(incular_text::TextLineRef<'_>) -> bool,
) -> usize {
    let (mut first, mut limit) = (0, layout.line_count());
    while first < limit {
        let mid = first + (limit - first) / 2;
        if past(layout.line(mid)) {
            limit = mid;
        } else {
            first = mid + 1;
        }
    }
    first
}
pub(super) fn line_for_caret(
    layout: &dyn TextGeometry,
    byte: usize,
    affinity: incular_text::TextAffinity,
) -> usize {
    let index = line_for_byte(layout, byte);
    if affinity == incular_text::TextAffinity::Downstream
        && layout
            .get_line(index)
            .is_some_and(|line| line.end() == byte && line.caret_end() == byte)
        && layout
            .get_line(index + 1)
            .is_some_and(|next| next.start() == byte)
    {
        // A soft wrap shares one byte offset between its two lines. Do
        // not move a caret across a hard newline that the selection owns.
        index + 1
    } else {
        index
    }
}

pub(super) fn caret_geometry(
    layout: &dyn TextGeometry,
    byte: usize,
    affinity: incular_text::TextAffinity,
) -> (f32, f32, f32) {
    let index = line_for_caret(layout, byte, affinity);
    let line = layout.get_line(index);
    (
        line.map_or(0., |_| {
            line_caret_x_for_affinity(layout, index, byte, affinity)
        }),
        index as f32 * layout.metrics().line_height,
        layout.metrics().line_height,
    )
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CaretOrigin {
    Logical,
    Painted,
}

/// The logical insertion point used for position lookup and selection handles.
pub(super) fn text_field_caret_geometry(
    layout: &FieldLayout,
    byte: usize,
    affinity: incular_text::TextAffinity,
    text_is_empty: bool,
    field: &TextFieldRender,
) -> (f32, f32, f32) {
    text_field_caret_geometry_with_origin(
        layout,
        byte,
        affinity,
        text_is_empty,
        field,
        CaretOrigin::Logical,
    )
}

/// An empty editor's placeholder must not decide the Start/End caret edge.
/// Flutter TextPainter resolves the empty paragraph against textDirection.
pub(super) fn text_field_caret_geometry_with_origin(
    layout: &FieldLayout,
    byte: usize,
    affinity: incular_text::TextAffinity,
    text_is_empty: bool,
    field: &TextFieldRender,
    origin: CaretOrigin,
) -> (f32, f32, f32) {
    let byte = text_field_display_offset(
        &field.controller,
        byte,
        field.obscure_text.then_some(field.obscuring_character),
        layout,
    );
    let (mut x, y, height) = if let FieldLayout::Whole(whole, _) = layout
        && let Some(slot) = whole
            .placeholders
            .iter()
            .filter(|slot| slot.index == byte)
            .max_by_key(|slot| slot.id)
    {
        // A placeholder's logical leading edge is its visual right in
        // an RTL run. Look at the adjacent text on this line before
        // falling back to the paragraph's base direction for an isolated box.
        let rtl = whole
            .lines
            .get(slot.line)
            .and_then(|line| {
                line.clusters
                    .iter()
                    .find(|cluster| cluster.range().end == byte)
                    .or_else(|| {
                        line.clusters
                            .iter()
                            .find(|cluster| cluster.range().start == byte)
                    })
            })
            .map_or(field.text_direction == TextDirection::Rtl, |cluster| {
                cluster.is_rtl()
            });
        let edge = slot.rect.origin.x + if rtl { slot.rect.size.width } else { 0. };
        let edge = if rtl && origin == CaretOrigin::Painted {
            edge - field.cursor_width
        } else {
            edge
        };
        (
            edge,
            slot.line as f32 * layout.metrics().line_height,
            layout.metrics().line_height,
        )
    } else {
        let line = line_for_caret(layout, byte, affinity);
        let height = layout.metrics().line_height;
        // TextPainter puts the full cursor to the left of an RTL run's
        // caret edge. Choose the run from the requested affinity, not
        // the paragraph direction: the two sides of a bidi boundary
        // can have different writing directions and x coordinates.
        let painted_edge = if origin == CaretOrigin::Painted {
            let last_line = line + 1 == layout.line_count();
            layout.get_line(line).and_then(|line| {
                if last_line
                    && affinity == incular_text::TextAffinity::Downstream
                    && byte == line.end()
                {
                    // At paragraph end Flutter treats a downstream caret as
                    // if a line break followed the text. Use the visual end
                    // in the base direction, including any hanging space,
                    // rather than the endpoint of an opposite-direction run.
                    return match field.text_direction {
                        TextDirection::Ltr => line.clusters().next_back().map(|edge| edge.right),
                        TextDirection::Rtl => line
                            .clusters()
                            .next()
                            .map(|edge| edge.left - field.cursor_width),
                    };
                }
                if field.cursor_width <= 0. {
                    return None;
                }
                let leading =
                    affinity == incular_text::TextAffinity::Downstream || byte == line.start();
                line.clusters().find_map(|cluster| {
                    let range = cluster.range();
                    let (anchor, x) = match (leading, cluster.is_rtl()) {
                        (true, false) => (range.start, cluster.left),
                        (true, true) => (range.start, cluster.right - field.cursor_width),
                        (false, false) => (range.end, cluster.right),
                        (false, true) => (range.end, cluster.left - field.cursor_width),
                    };
                    (anchor == byte).then_some(x)
                })
            })
        } else {
            None
        };
        (
            painted_edge.unwrap_or_else(|| line_caret_x_for_affinity(layout, line, byte, affinity)),
            line as f32 * height,
            height,
        )
    };
    if text_is_empty
        && field.controller.preedit().is_none()
        && matches!(field.text_align, TextAlign::Start | TextAlign::End)
        && let Some(line) = layout.get_line(0)
    {
        x = match rendering::physical_text_align(field.text_align, field.text_direction) {
            TextAlign::Left => line.offset(),
            TextAlign::Right => line.offset() + line.width(),
            _ => unreachable!("Start/End resolve to physical alignment"),
        };
    }
    (x, y, height)
}

// A selection box spans adjacent selected clusters in the same visual
// direction. Unlike highlight painting, an incomplete cluster owns no box.
fn selection_box_on_line(
    line: incular_text::TextLineRef<'_>,
    range: TextRange,
    last: bool,
) -> Option<Rect> {
    let mut runs = line.clusters().filter(|cluster| {
        let source = cluster.range();
        cluster.left < cluster.right && range.start <= source.start && source.end <= range.end
    });
    let mut edge = runs.next()?;
    for cluster in runs {
        if cluster.is_rtl() == edge.is_rtl()
            && cluster.left <= edge.right
            && edge.left <= cluster.right
        {
            edge.left = edge.left.min(cluster.left);
            edge.right = edge.right.max(cluster.right);
        } else if last {
            edge = cluster;
        } else {
            break;
        }
    }
    Some(Rect::from_origin_size(
        Offset::new(edge.left, line.top()),
        Size::new(edge.right - edge.left, line.shaped().height),
    ))
}

fn composing_text_bounds(layout: &dyn TextGeometry, range: TextRange, text: &str) -> Option<Rect> {
    // Find the first potentially intersecting line without traversing
    // all earlier paragraphs in a large document. An explicit line break at
    // the caret end can have a zero-width box.
    let first = first_line(layout, |line| range.start <= line.caret_end());

    let mut left = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    let mut top = f32::INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    for index in first..layout.line_count() {
        let line = layout.line(index);
        if line.start() >= range.end {
            break;
        }
        let blank_end = line.caret_end();
        let mut line_left = f32::INFINITY;
        let mut line_right = f32::NEG_INFINITY;
        for cluster in line.clusters() {
            let source = cluster.range();
            // A shaped glyph crossing either endpoint is not selected.
            if cluster.left < cluster.right
                && range.start <= source.start
                && source.end <= range.end
            {
                line_left = line_left.min(cluster.left);
                line_right = line_right.max(cluster.right);
            }
        }
        let has_line_break = text
            .get(blank_end..range.end)
            .is_some_and(|ending| ending.starts_with(['\n', '\r']));
        if range.start <= blank_end && has_line_break {
            let x = line_caret_x_for_affinity(
                layout,
                index,
                blank_end,
                incular_text::TextAffinity::Upstream,
            );
            line_left = line_left.min(x);
            line_right = line_right.max(x);
        }
        if line_left <= line_right {
            left = left.min(line_left);
            right = right.max(line_right);
            top = top.min(line.top());
            bottom = bottom.max(line.top() + line.shaped().height);
        }
    }
    (left <= right).then(|| {
        Rect::from_origin_size(
            Offset::new(left, top),
            Size::new(right - left, bottom - top),
        )
    })
}

pub(super) fn intersect_paragraph_selection(
    fragment: TextRange,
    selection: TextRange,
) -> Option<TextRange> {
    let start = fragment.start.max(selection.start);
    let end = fragment.end.min(selection.end);
    (start < end).then(|| TextRange::new(start, end))
}

pub(super) fn selection_rects<'a>(
    layout: &'a (dyn TextGeometry + 'a),
    selection: TextRange,
    scroll_x: f32,
    scroll_y: f32,
    top: f32,
) -> impl Iterator<Item = Rect> + 'a {
    // Only the lines the selection meets have boxes, and it often covers a
    // few lines of a long document.
    let first = first_line(layout, |line| selection.start < line.end());
    let end = first_line(layout, |line| selection.end <= line.start());
    (first..end).flat_map(move |index| {
        let line = layout.line(index);
        let start = selection.start.max(line.start());
        let end = selection.end.min(line.end());
        // Direction geometry lives in Text: project the stored
        // cluster spans and frame each visual segment. This keeps
        // paint, hit testing, and selection areas on one policy.
        let y = index as f32 * layout.metrics().line_height - scroll_y + top;
        line.selection_spans(start, end)
            .into_iter()
            .map(move |(left, right)| {
                Rect::from_origin_size(
                    Offset::new(left - scroll_x, y),
                    Size::new((right - left).max(1.), layout.metrics().line_height),
                )
            })
    })
}

fn selection_member_index(
    entries: &[SelectionMember],
    point: StaticSelectionPoint,
) -> Option<usize> {
    // Exact source boundaries always win, including a caret just before
    // or after a placeholder. A point inside a placeholder clamps to the
    // nearest literal member of the same paragraph.
    entries
        .iter()
        .position(|member| {
            member.element == point.element
                && (member.range.start..=member.range.end).contains(&point.byte)
        })
        .or_else(|| {
            entries
                .iter()
                .enumerate()
                .filter(|(_, member)| member.element == point.element)
                .min_by_key(|(_, member)| {
                    point
                        .byte
                        .abs_diff(point.byte.clamp(member.range.start, member.range.end))
                })
                .map(|(index, _)| index)
        })
}

#[derive(Clone, Copy)]
struct SelectionSlice {
    first: (usize, usize),
    last: (usize, usize),
    backward: bool,
}

impl SelectionSlice {
    fn new(
        tree: &WidgetTree,
        entries: &[SelectionMember],
        selection: StaticSelection,
    ) -> Option<Self> {
        let locate = |point: StaticSelectionPoint| {
            let index = selection_member_index(entries, point)?;
            let member = entries.get(index)?;
            let text = tree.selectable_text_value(member.element)?;
            let byte = point.byte.clamp(member.range.start, member.range.end);
            Some((index, valid_boundary(text, byte.min(text.len()))))
        };
        let anchor = locate(selection.anchor)?;
        let extent = locate(selection.extent)?;
        Some(Self {
            first: anchor.min(extent),
            last: anchor.max(extent),
            backward: anchor > extent,
        })
    }

    fn range(self, index: usize, member: TextRange) -> Option<TextRange> {
        if !(self.first.0..=self.last.0).contains(&index) {
            return None;
        }
        let start = if index == self.first.0 {
            self.first.1
        } else {
            member.start
        };
        let end = if index == self.last.0 {
            self.last.1
        } else {
            member.end
        };
        (start < end).then_some(TextRange::new(start, end))
    }
}

fn selected_member_ranges<'a>(
    tree: &WidgetTree,
    entries: &'a [SelectionMember],
    selection: StaticSelection,
    element: ElementId,
) -> impl Iterator<Item = TextRange> + 'a {
    let slice = SelectionSlice::new(tree, entries, selection);
    entries
        .iter()
        .enumerate()
        .filter_map(move |(index, member)| {
            (member.element == element).then_some(())?;
            slice?.range(index, member.range)
        })
}

/// Reports directed UTF-16 offsets in the concatenated selectable members.
/// Hits, paint and member boundaries stay byte-indexed.
fn selection_content_range(
    tree: &WidgetTree,
    entries: &[SelectionMember],
    selection: StaticSelection,
) -> Option<SelectedContentRange> {
    let offsets = [selection.anchor, selection.extent].map(|point| {
        let index = selection_member_index(entries, point)?;
        let mut offset = 0usize;
        for (current, member) in entries.iter().enumerate().take(index + 1) {
            let end = if current == index {
                point.byte.clamp(member.range.start, member.range.end)
            } else {
                member.range.end
            };
            let text = tree.selectable_text_value(member.element)?;
            let text = text.get(member.range.start..valid_boundary(text, end.min(text.len())))?;
            offset += if text.is_ascii() {
                text.len()
            } else {
                text.encode_utf16().count()
            };
        }
        Some(offset)
    });
    Some(SelectedContentRange::new(offsets[0]?, offsets[1]?))
}

fn static_selection_text(
    tree: &WidgetTree,
    entries: &[SelectionMember],
    selection: StaticSelection,
) -> String {
    let Some(slice) = SelectionSlice::new(tree, entries, selection) else {
        return String::new();
    };
    entries
        .iter()
        .enumerate()
        .filter_map(|(index, member)| {
            let range = slice.range(index, member.range)?;
            tree.selectable_text_value(member.element)?
                .get(range.start..range.end)
        })
        .collect()
}

/// The editor's first-line origin; styled single-line controls can center it.
/// Raw EditableText and multiline controls start at the top padding.
pub(super) fn text_field_content_top(
    field: &TextFieldRender,
    height: f32,
    line_height: f32,
    padding: incular_config::EdgeInsets,
) -> f32 {
    if !field.multiline && field.center_single_line {
        padding.top + ((height - padding.vertical() - line_height) / 2.).max(0.)
    } else {
        padding.top
    }
}

fn selectable_paragraph_boundary(
    text: &str,
    byte: usize,
    affinity: incular_text::TextAffinity,
) -> (usize, usize) {
    let boundary = incular_text::TextBoundaryKind::Paragraph;
    let leading_pos = byte as isize
        - isize::from(byte == text.len() || affinity == incular_text::TextAffinity::Upstream);
    (
        boundary.leading_at(text, leading_pos).unwrap_or(0),
        boundary
            .trailing_at(text, byte as isize)
            .unwrap_or(text.len()),
    )
}

// A wrapper of only WidgetSpans has no text of its own for the region to
// register. Each visible, enabled inline child owns its actual content.
fn owns_only_inline_selection_children(widget: &Widget) -> bool {
    matches!(widget.kind(),
        WidgetKind::Text { text, inline: Some(_), .. }
            if text.chars().all(|ch| ch == '\u{fffc}'))
}
