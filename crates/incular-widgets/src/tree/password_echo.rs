//! Geometry for a host-approved, short-lived password echo.
//! The render state stores positions and a deadline, never a character.

use std::rc::Rc;

use incular_core::time::Instant;
use incular_text::TextEditingController;

use super::{DirtyFlags, ElementId, RenderKind, RenderObjectId, WidgetTree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PasswordProjection {
    source_byte: usize,
    source_len: usize,
    unit: usize,
    mask_len: usize,
}

impl PasswordProjection {
    pub(crate) fn display_byte(self, masked: usize) -> usize {
        if masked > self.unit * self.mask_len {
            masked - self.mask_len + self.source_len
        } else {
            masked
        }
    }

    pub(crate) fn masked_byte(self, display: usize) -> usize {
        let start = self.unit * self.mask_len;
        if display <= start {
            display
        } else if display < start + self.source_len {
            start
        } else {
            display - self.source_len + self.mask_len
        }
    }

    /// Materialize only the displayed string for a single shaping call.
    pub(super) fn with_display<R>(
        self,
        controller: &TextEditingController,
        mask: char,
        shape: impl FnOnce(&str) -> R,
    ) -> R {
        controller.with_value(|value| {
            let display = value
                .text
                .get(self.source_byte..self.source_byte + self.source_len);
            let units = value.text.encode_utf16().count();
            let mut result = String::with_capacity(self.display_byte(units * self.mask_len));
            if let Some(echo) = display.filter(|_| self.unit < units) {
                result.extend(std::iter::repeat_n(mask, self.unit));
                result.push_str(echo);
                result.extend(std::iter::repeat_n(mask, units - self.unit - 1));
            } else {
                result.extend(std::iter::repeat_n(mask, units));
            }
            shape(&result)
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct PendingEcho {
    projection: PasswordProjection,
    content_revision: u64,
    deadline: Instant,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PasswordEchoState {
    pending: Option<PendingEcho>,
    pub(crate) laid_out: Option<Rc<PasswordProjection>>,
}

impl PasswordEchoState {
    pub(crate) fn retire(&mut self) -> bool {
        self.pending.take().is_some() || self.laid_out.is_some()
    }
}

impl WidgetTree {
    /// Grants a transient paint echo at the accepted insertion position of
    /// a mounted focused editor, or retires it on an explicit host reset.
    #[doc(hidden)]
    pub fn set_text_field_password_echo(
        &mut self,
        field: ElementId,
        echo: Option<(usize, Instant)>,
    ) -> bool {
        let Some(render) = self.render_id(field) else {
            return false;
        };
        let node = self.render_live_mut(render, "mounted password field");
        let RenderKind::TextField(spec) = node.object.kind() else {
            return false;
        };
        let pending = echo.and_then(|(source_byte, deadline)| {
            if !spec.obscure_text
                || spec.read_only
                || !spec.enabled
                || spec.controller.preedit().is_some()
            {
                return None;
            }
            let projection = spec.controller.with_value(|value| {
                if value.composing.is_some() {
                    return None;
                }
                let prefix = value.text.get(..source_byte)?;
                let echo = value.text.get(source_byte..)?.chars().next()?;
                if echo.len_utf16() != 1 || echo.is_control() {
                    return None;
                }
                Some(PasswordProjection {
                    source_byte,
                    source_len: echo.len_utf8(),
                    unit: prefix.encode_utf16().count(),
                    mask_len: spec.obscuring_character.len_utf8(),
                })
            })?;
            Some(PendingEcho {
                projection,
                content_revision: spec.controller.revisions().0,
                deadline,
            })
        });
        let state = node
            .text_field_state_mut()
            .expect("mounted password field state");
        let pending = pending.filter(|_| state.focused);
        if pending.is_none()
            && state
                .password_echo
                .as_ref()
                .is_none_or(|state| state.pending.is_none())
        {
            return false;
        }
        state.password_echo.get_or_insert_with(Box::default).pending = pending;
        self.mark_render_dirty(render, DirtyFlags::LAYOUT | DirtyFlags::PAINT, true);
        true
    }

    /// Ends the echo of a field at `deadline` if it would last longer.
    #[doc(hidden)]
    pub fn shorten_text_field_password_echo(&mut self, field: ElementId, deadline: Instant) {
        let pending = self
            .render_id(field)
            .and_then(|render| {
                self.render_live_mut(render, "mounted password field")
                    .text_field_state_mut()
            })
            .and_then(|state| state.password_echo.as_mut())
            .and_then(|state| state.pending.as_mut());
        if let Some(pending) = pending {
            pending.deadline = pending.deadline.min(deadline);
        }
    }

    #[doc(hidden)]
    #[must_use]
    pub fn text_field_password_deadline(&self, field: ElementId) -> Option<Instant> {
        let node = self.renders.get(self.render_id(field)?.0)?;
        let state = node.text_field_state()?.password_echo.as_ref()?;
        let echo = state.pending?;
        Some(echo.deadline)
    }

    pub(super) fn password_projection_for_layout(
        &mut self,
        render: RenderObjectId,
        controller: &TextEditingController,
        mask: Option<char>,
    ) -> Option<PasswordProjection> {
        let state = self.text_field_state_live_mut(render);
        let state = state.password_echo.as_mut()?;
        let pending = state.pending.filter(|pending| {
            mask.is_some_and(|mask| mask.len_utf8() == pending.projection.mask_len)
                && pending.content_revision == controller.revisions().0
                && controller.preedit().is_none()
                && controller.with_value(|value| value.composing.is_none())
        });
        let Some(pending) = pending else {
            self.text_field_state_live_mut(render).password_echo = None;
            return None;
        };
        if state.laid_out.as_deref() != Some(&pending.projection) {
            state.laid_out = Some(Rc::new(pending.projection));
        }
        Some(pending.projection)
    }
}
