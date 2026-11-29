use super::{ElementId, Runtime, TextInputClientId};
use incular_core::{Offset, time::Instant};
use incular_platform::{FloatingCursorDragState, FlutterFloatingCursorPoint};
use incular_text::{TextAffinity, TextEditingController, TextSelection};
use incular_widgets::FloatingCaretGeometry;
use std::time::Duration;

const RESET_DURATION: Duration = Duration::from_millis(125);

pub(super) struct FloatingCaretRun {
    field: ElementId,
    client: TextInputClientId,
    controller: TextEditingController,
    anchor: Offset,
    input_origin: Offset,
    rebase_at_edges: bool,
    offset: Offset,
    text: (usize, TextAffinity),
    x: AxisBounds,
    y: AxisBounds,
    settling_at: Option<Instant>,
}

#[derive(Clone, Copy, Default)]
struct AxisBounds {
    relative_origin: f32,
    previous: Option<f32>,
    overshoot: i8,
}

impl AxisBounds {
    fn bound(&mut self, raw: f32, min: f32, max: f32) -> f32 {
        let delta = self.previous.map_or(0., |previous| raw - previous);
        if self.overshoot < 0 && delta > 0. {
            self.relative_origin = raw - min;
            self.overshoot = 0;
        } else if self.overshoot > 0 && delta < 0. {
            self.relative_origin = raw - max;
            self.overshoot = 0;
        }
        let local = raw - self.relative_origin;
        if local < min && delta < 0. {
            self.overshoot = -1;
        } else if local > max && delta > 0. {
            self.overshoot = 1;
        }
        self.previous = Some(raw);
        local.clamp(min, max)
    }
}

impl FloatingCaretRun {
    fn bound(&mut self, point: Offset, geometry: FloatingCaretGeometry) {
        if !self.rebase_at_edges {
            self.offset = Offset::new(
                point.x.clamp(geometry.minimum.x, geometry.maximum.x),
                point.y.clamp(geometry.minimum.y, geometry.maximum.y),
            );
            return;
        }
        self.offset = Offset::new(
            self.x
                .bound(point.x, geometry.minimum.x, geometry.maximum.x),
            self.y
                .bound(point.y, geometry.minimum.y, geometry.maximum.y),
        );
    }
}

impl Runtime {
    pub(super) fn has_floating_caret_for(&self, field: ElementId) -> bool {
        self.floating_caret.as_ref().is_some_and(|run| {
            run.field == field
                && self.active_flutter_editable_client() == Some(run.client)
                && self.tree.text_controller(field).as_ref() == Some(&run.controller)
        })
    }

    /// Updates the active editor's floating cursor from an absolute
    /// gesture coordinate. A Start establishes the gesture origin;
    /// subsequent updates are relative to it. The Flutter wire adapter
    /// separately normalizes keyboard Start messages to an origin of zero.
    pub fn update_floating_cursor(&mut self, point: FlutterFloatingCursorPoint) -> bool {
        self.update_floating_cursor_at(point, self.input_now())
    }

    /// Updates the active editor using the same monotonic clock as
    /// `run_frame_at`, so reset animation samples can use input event time.
    pub fn update_floating_cursor_at(
        &mut self,
        point: FlutterFloatingCursorPoint,
        at: Instant,
    ) -> bool {
        self.adopt_external_focus_change();
        let Some(client) = self.active_flutter_editable_client() else {
            return false;
        };
        self.dispatch_floating_cursor(client, point, None, at);
        true
    }

    /// Starts a floating cursor at a viewport-local point, such as the
    /// position of a long press. The supplied text offset and affinity
    /// identify the initial background caret. The drag remains anchored
    /// to this start point when it moves past a viewport edge.
    pub fn start_floating_cursor_at(
        &mut self,
        input_origin: Offset,
        local_position: Offset,
        text_offset: usize,
        affinity: TextAffinity,
    ) -> bool {
        self.adopt_external_focus_change();
        let Some(client) = self.active_flutter_editable_client() else {
            return false;
        };
        if !local_position.x.is_finite()
            || !local_position.y.is_finite()
            || !input_origin.x.is_finite()
            || !input_origin.y.is_finite()
        {
            return false;
        }
        self.dispatch_floating_cursor(
            client,
            FlutterFloatingCursorPoint {
                state: FloatingCursorDragState::Start,
                offset: input_origin,
            },
            Some((local_position, text_offset, affinity)),
            self.input_now(),
        );
        true
    }

    pub(crate) fn dispatch_flutter_floating_cursor(
        &mut self,
        client: TextInputClientId,
        point: FlutterFloatingCursorPoint,
    ) {
        self.dispatch_floating_cursor(client, point, None, self.input_now());
    }

    fn dispatch_floating_cursor(
        &mut self,
        client: TextInputClientId,
        point: FlutterFloatingCursorPoint,
        start_location: Option<(Offset, usize, TextAffinity)>,
        at: Instant,
    ) {
        let Some(field) = self.focused else {
            return;
        };
        match point.state {
            FloatingCursorDragState::Start => {
                if !point.offset.x.is_finite() || !point.offset.y.is_finite() {
                    return;
                }
                if let Some(previous) = self.floating_caret.take() {
                    self.tree.set_floating_caret(previous.field, None);
                }
                let Some(controller) = self.tree.text_controller(field) else {
                    return;
                };
                let Some(selection) = controller.selection_if_set() else {
                    return;
                };
                let text = start_location.map_or(
                    (selection.base, controller.caret_affinity()),
                    |(_, offset, affinity)| (offset, affinity),
                );
                let Some(geometry) = self.tree.floating_caret_geometry(field, text.0, text.1)
                else {
                    return;
                };
                let caret = geometry.caret;
                let anchor = Offset::new(
                    caret.origin.x + caret.size.width * 0.5,
                    caret.origin.y + (caret.size.height - geometry.preferred_height) * 0.5,
                );
                let anchor = start_location.map_or(anchor, |(position, _, _)| {
                    position - Offset::new(0., geometry.preferred_height * 0.5)
                });
                let mut run = FloatingCaretRun {
                    field,
                    client,
                    controller,
                    text,
                    anchor,
                    input_origin: point.offset,
                    rebase_at_edges: start_location.is_none(),
                    offset: anchor,
                    x: AxisBounds::default(),
                    y: AxisBounds::default(),
                    settling_at: None,
                };
                run.bound(anchor, geometry);
                self.tree.set_floating_caret_with_anchor(
                    field,
                    Some(geometry.floating_rect_at(run.offset, 1.)),
                    Some(run.text),
                );
                self.floating_caret = Some(run);
            }
            FloatingCursorDragState::Update => {
                if !self.floating_caret.as_ref().is_some_and(|run| {
                    run.field == field && run.client == client && run.settling_at.is_none()
                }) {
                    return;
                }
                let mut run = self
                    .floating_caret
                    .take()
                    .expect("validated floating caret");
                if self.tree.text_controller(field).as_ref() != Some(&run.controller) {
                    self.tree.set_floating_caret(field, None);
                    return;
                }
                let Some(geometry) = self
                    .tree
                    .floating_caret_geometry(field, run.text.0, run.text.1)
                else {
                    self.tree.set_floating_caret(field, None);
                    return;
                };
                let raw = run.anchor + (point.offset - run.input_origin);
                if !raw.x.is_finite() || !raw.y.is_finite() {
                    self.floating_caret = Some(run);
                    return;
                }
                run.bound(raw, geometry);
                let center = run.offset + Offset::new(0., geometry.preferred_height * 0.5);
                let world = geometry.world.transform_point(center);
                if world.x.is_finite()
                    && world.y.is_finite()
                    && let Some(text) = self.tree.text_field_position_at(field, world)
                {
                    run.text = text;
                }
                self.tree.set_floating_caret_with_anchor(
                    field,
                    Some(geometry.floating_rect_at(run.offset, 1.)),
                    Some(run.text),
                );
                self.floating_caret = Some(run);
            }
            FloatingCursorDragState::End => {
                let Some(run) = self.floating_caret.as_mut().filter(|run| {
                    run.field == field && run.client == client && run.settling_at.is_none()
                }) else {
                    return;
                };
                run.settling_at = Some(at);
            }
        }
        self.frame_requested = true;
    }

    pub(super) fn sample_floating_caret(&mut self, now: Instant) -> bool {
        let Some(run) = self.floating_caret.take() else {
            return false;
        };
        if self.focused != Some(run.field)
            || self.active_flutter_editable_client() != Some(run.client)
            || self.tree.text_controller(run.field).as_ref() != Some(&run.controller)
        {
            self.tree.set_floating_caret(run.field, None);
            return false;
        }
        let Some(started) = run.settling_at else {
            self.floating_caret = Some(run);
            return false;
        };
        let Some(geometry) = self
            .tree
            .floating_caret_geometry(run.field, run.text.0, run.text.1)
        else {
            self.tree.set_floating_caret(run.field, None);
            return false;
        };
        let elapsed = now.saturating_duration_since(started);
        if elapsed > RESET_DURATION {
            self.tree.set_floating_caret(run.field, None);
            if let Some(controller) = self.tree.text_controller(run.field)
                && controller
                    .selection_if_set()
                    .is_some_and(TextSelection::is_collapsed)
            {
                let selection = TextSelection::collapsed(run.text.0);
                controller.set_selection_with_affinity(selection, run.text.1);
                self.report_text_selection_changed(
                    run.field,
                    controller.selection(),
                    incular_text::SelectionChangedCause::ForcePress,
                );
                controller.reset_caret(now);
            }
            return false;
        }

        let time = elapsed.as_secs_f32() / RESET_DURATION.as_secs_f32();
        let amount = 1. - (1. - time) * (1. - time);
        let destination = geometry.caret.origin
            + Offset::new(
                0.,
                (geometry.caret.size.height - geometry.preferred_height) * 0.5,
            );
        let start = run.offset;
        let delta = destination - start;
        // Interpolate from the final drag point, not the previous frame's
        // sample. Otherwise the reset trajectory changes with refresh rate.
        let sampled = start + Offset::new(delta.x * amount, delta.y * amount);
        self.tree.set_floating_caret(
            run.field,
            Some(geometry.floating_rect_at(sampled, 1. - amount)),
        );
        self.floating_caret = Some(run);
        true
    }
}
