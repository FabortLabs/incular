//! Pointer routing for explicitly mounted RawScrollbar overlays.
use super::*;
use crate::advanced_scrolling::RawScrollbarPart;
use incular_core::{PointerDeviceKind, PointerPhase};

#[derive(Clone, Copy, Debug)]
pub(super) enum ExplicitScrollbarPress {
    Thumb(RenderObjectId),
    Track {
        render: RenderObjectId,
        start: Offset,
        kind: PointerDeviceKind,
        slop_squared: f32,
        deadline: Option<Instant>,
    },
}

impl ExplicitScrollbarPress {
    pub(super) const fn render(self) -> RenderObjectId {
        match self {
            Self::Thumb(render) | Self::Track { render, .. } => render,
        }
    }
}

fn movement_squared(start: Offset, point: Offset) -> f32 {
    let delta = point - start;
    delta.x * delta.x + delta.y * delta.y
}

impl WidgetTree {
    /// After layout, controllers have had a chance to attach. Also check a
    /// hidden interactive bar when eligible descendant movement first reveals
    /// it. A mere metrics update, or a noninteractive hidden bar, stays valid.
    #[cfg(debug_assertions)]
    pub(super) fn validate_visible_scrollbar_positions(&self) -> Result<(), super::TreeError> {
        use crate::advanced_scrolling::raw_scrollbar::ScrollbarControllerSource;

        for element in &self.tracked.raw_scrollbars {
            let Some(render) = self.render_id(*element) else {
                continue;
            };
            let Some(node) = self.renders.get(render.0).filter(|node| !node.parked) else {
                continue;
            };
            let Some(bar) = node
                .raw_scrollbar_state()
                .and_then(|state| state.scrollbar.as_ref())
            else {
                continue;
            };
            let movement = bar.take_unbacked_motion();
            if !(bar.style().thumb_visibility == Some(true) || bar.style().interactive && movement)
                || bar.controller().has_scrollbar_position()
            {
                continue;
            }
            let reason = match bar.controller_source() {
                ScrollbarControllerSource::Primary => concat!(
                    "The Scrollbar's ScrollController has no ScrollPosition attached.\n",
                    "A Scrollbar cannot be painted without a ScrollPosition.\n",
                    "The Scrollbar attempted to use the PrimaryScrollController. This ScrollController should be associated with the ScrollView that the Scrollbar is being applied to.\n",
                    "If a ScrollController has not been provided, the PrimaryScrollController is used by default on mobile platforms for ScrollViews with an Axis.vertical scroll direction.\n",
                    "To use the PrimaryScrollController explicitly, set ScrollView.primary to true on the Scrollable widget.",
                ),
                ScrollbarControllerSource::MissingPrimary => concat!(
                    "A ScrollController is required when Scrollbar.thumbVisibility is true. ",
                    "The Scrollbar was not provided a ScrollController, and attempted to use ",
                    "the PrimaryScrollController, but none was found.",
                ),
                ScrollbarControllerSource::Explicit => {
                    "The Scrollbar's ScrollController has no ScrollPosition attached. Use the same ScrollController for the scrollbar and its scroll view."
                }
            };
            return Err(super::TreeError::InvalidWidgetConfiguration {
                widget: "RawScrollbar",
                reason: reason.into(),
            });
        }
        Ok(())
    }

    /// The retained foreground of an ancestor paints on top of every
    /// scrollbar on its child path. Sibling overlays outside the hit path
    /// must not steal the event.
    fn explicit_scrollbar_on_path<T>(
        &self,
        point: Offset,
        hit: &PointerHitTest,
        mut accepts: impl FnMut(&RawScrollbar, Size, Offset) -> Option<T>,
    ) -> Option<(RenderObjectId, Offset, T)> {
        if self.tracked.raw_scrollbars.is_empty() {
            return None;
        }
        let mut render = hit.target();
        let mut found = None;
        while let Some(id) = render {
            let Some(node) = self.renders.get(id.0) else {
                break;
            };
            if let Some(scrollbar) = node
                .raw_scrollbar_state()
                .and_then(|state| state.scrollbar.as_ref())
                && !node.parked
                && let Some(local) = self.scrollbar_local_point(id, point)
                && let Some(target) = accepts(scrollbar, node.size, local)
            {
                found = Some((id, local, target));
            }
            render = node.parent;
        }
        found
    }

    /// During a native thumb drag the foreground painter still covers
    /// the track, but declines wheel input there. The covered viewport
    /// cannot claim that signal. Elsewhere it remains wheel-scrollable.
    pub(super) fn dragging_explicit_scrollbar_covers_wheel(&self, point: Offset) -> bool {
        if cfg!(target_arch = "wasm32") {
            return false;
        }
        let Some(ExplicitScrollbarPress::Thumb(render)) = self.input.explicit_scrollbar_press
        else {
            return false;
        };
        let hit = self.pointer_hit_test(point);
        self.explicit_scrollbar_on_path(point, &hit, |bar, size, local| {
            (bar.style().interactive && bar.geometry(size).track_contains(local))
                .then(|| bar.has_current_thumb_drag())
        })
        .is_some_and(|(id, _, dragging)| id == render && dragging)
    }

    /// Resolves an overlay cursor for a physical mouse. The runtime
    /// supplies whether this mouse owns the existing primary thumb press.
    #[doc(hidden)]
    pub fn explicit_scrollbar_mouse_cursor(
        &self,
        point: Offset,
        hit: &PointerHitTest,
        owns_press: bool,
    ) -> Option<crate::MouseCursor> {
        if self.tracked.raw_scrollbars.is_empty() {
            return None;
        }
        let hovered = self
            .explicit_scrollbar_on_path(point, hit, |bar, size, local| {
                bar.over_scrollbar(size, local, PointerDeviceKind::Mouse, true)
                    .then_some(())
            })
            .map(|(render, _, ())| render);
        let candidate = hovered.or_else(|| {
            self.explicit_scrollbar_on_path(point, hit, |_, _, _| Some(()))
                .map(|(render, _, ())| render)
        });
        let dragged = if let Some(ExplicitScrollbarPress::Thumb(render)) =
            self.input.explicit_scrollbar_press
            && (owns_press || candidate == Some(render))
            && let Some(node) = self.renders.get(render.0)
            && !node.parked
            && node
                .raw_scrollbar_state()
                .and_then(|state| state.scrollbar.as_ref())
                .is_some_and(|bar| bar.captures_cursor(node.size))
        {
            Some(render)
        } else {
            None
        };
        let render = dragged.or(candidate)?;
        let element = self.elements.get(self.element_for_render(render)?.0)?;
        let WidgetKind::RawScrollbar {
            cursor: Some(cursor),
            ..
        } = element.widget.kind()
        else {
            return None;
        };
        let node = self.renders.get(render.0)?;
        let bar = node.raw_scrollbar_state()?.scrollbar.as_ref()?;
        let enabled = bar.style().interactive;
        // Like a MouseRegion, a stationary pointer retains its last hover
        // when only the thumb ceases to exist. New pointer movement will
        // classify the updated hit area and release the stale hover.
        let stationary_hover = enabled
            && !bar.cursor_enabled(node.size)
            && self.input.explicit_scrollbar_hover == Some(render);
        let state = crate::ScrollbarCursorState {
            hovered: hovered == Some(render) || stationary_hover,
            dragged: dragged == Some(render),
            disabled: !enabled,
        };
        let resolved = cursor.resolve(state);
        resolved.filter(|_| !state.disabled && (state.hovered || state.dragged))
    }

    fn explicit_scrollbar_mut(
        &mut self,
        render: RenderObjectId,
    ) -> Option<(&mut RawScrollbar, Size)> {
        let node = self.renders.get_mut(render.0)?;
        let size = node.size;
        Some((node.raw_scrollbar_state_mut()?.scrollbar.as_mut()?, size))
    }

    fn activate_explicit_scrollbar_track(
        &mut self,
        render: RenderObjectId,
        point: Offset,
        kind: PointerDeviceKind,
    ) {
        if let Some(local) = self.scrollbar_local_point(render, point)
            && let Some((scrollbar, size)) = self.explicit_scrollbar_mut(render)
            && scrollbar.press_part(size, local, kind) == Some(RawScrollbarPart::Track)
            && scrollbar.animate_track_page(size, local)
        {
            self.diagnostics.scroll_events += 1;
        }
    }

    /// Advances the track's tap-down deadline on the Runtime frame clock.
    /// Returns true only while a held press still awaits its deadline.
    #[doc(hidden)]
    pub fn pump_explicit_scrollbar_track_press(&mut self, now: Instant) -> bool {
        let Some(ExplicitScrollbarPress::Track {
            render,
            start,
            kind,
            slop_squared,
            deadline: Some(deadline),
        }) = self.input.explicit_scrollbar_press
        else {
            return false;
        };
        if now < deadline {
            return true;
        }
        self.input.explicit_scrollbar_press = Some(ExplicitScrollbarPress::Track {
            render,
            start,
            kind,
            slop_squared,
            deadline: None,
        });
        self.activate_explicit_scrollbar_track(render, start, kind);
        false
    }

    /// Handles a mounted RawScrollbar contact before its viewport can
    /// enroll the same pointer in the ordinary scroll gesture arena.
    #[doc(hidden)]
    pub fn explicit_scrollbar_pointer_with_hit(
        &mut self,
        phase: PointerPhase,
        point: Offset,
        kind: PointerDeviceKind,
        hit: &PointerHitTest,
        hover: bool,
        now: Instant,
    ) -> bool {
        if let Some(press) = self.input.explicit_scrollbar_press {
            return match phase {
                PointerPhase::Move => {
                    match press {
                        ExplicitScrollbarPress::Thumb(render) => {
                            if let Some(local) = self.scrollbar_local_point(render, point)
                                && let Some((scrollbar, size)) = self.explicit_scrollbar_mut(render)
                                && scrollbar.move_thumb_at(size, local, now)
                            {
                                self.diagnostics.scroll_events += 1;
                            }
                        }
                        ExplicitScrollbarPress::Track {
                            render,
                            start,
                            kind,
                            slop_squared,
                            deadline: Some(_),
                        } if movement_squared(start, point) > slop_squared => {
                            self.input.explicit_scrollbar_press =
                                Some(ExplicitScrollbarPress::Track {
                                    render,
                                    start,
                                    kind,
                                    slop_squared,
                                    deadline: None,
                                });
                        }
                        ExplicitScrollbarPress::Track { .. } => {}
                    }
                    true
                }
                PointerPhase::Up | PointerPhase::Cancel => {
                    self.input.explicit_scrollbar_press = None;
                    match press {
                        ExplicitScrollbarPress::Thumb(render) => {
                            self.input.hover_hit_revision =
                                self.input.hover_hit_revision.wrapping_add(1);
                            if let Some((scrollbar, _)) = self.explicit_scrollbar_mut(render)
                                && let Some((activity, simulation)) =
                                    scrollbar.release_thumb_at(now, phase == PointerPhase::Cancel)
                            {
                                let controller = activity.controller().clone();
                                let from = controller.offset();
                                self.input.scroll_flings.push(ScrollFlingDriver {
                                    _completion: None,
                                    geometry: None,
                                    sample_initial_origin: controller
                                        .attached_physics()
                                        .has_ballistic_factory(),
                                    ignores_child_pointers: !controller.metrics().out_of_range(),
                                    overscroll: simulation.may_overscroll(),
                                    simulation: simulation.into(),
                                    started: None,
                                    simulated: from,
                                    expected_offset: from,
                                    expected_revision: controller.revision(),
                                    elapsed: 0.,
                                    controller,
                                    activity,
                                });
                            }
                        }
                        ExplicitScrollbarPress::Track {
                            render,
                            start,
                            kind,
                            slop_squared,
                            deadline: Some(_),
                        } if phase == PointerPhase::Up
                            && movement_squared(start, point) <= slop_squared =>
                        {
                            self.activate_explicit_scrollbar_track(render, start, kind);
                        }
                        ExplicitScrollbarPress::Track { .. } => {}
                    }
                    true
                }
                PointerPhase::Down => true,
                PointerPhase::Exit => self.exit_explicit_scrollbar_hover(),
                PointerPhase::Enter => false,
            };
        }
        match phase {
            PointerPhase::Down => {
                let Some((render, local, part)) =
                    self.explicit_scrollbar_on_path(point, hit, |bar, size, local| {
                        bar.press_part(size, local, kind)
                    })
                else {
                    return false;
                };
                let press = match part {
                    RawScrollbarPart::Thumb => {
                        let Some((scrollbar, size)) = self.explicit_scrollbar_mut(render) else {
                            return false;
                        };
                        scrollbar.begin_thumb_drag_at(size, local, now);
                        self.input.hover_hit_revision =
                            self.input.hover_hit_revision.wrapping_add(1);
                        ExplicitScrollbarPress::Thumb(render)
                    }
                    RawScrollbarPart::Track => {
                        let settings = self
                            .element_for_render(render)
                            .map_or(self.environment.gesture_settings, |element| {
                                self.gesture_settings_at(element)
                            });
                        let slop = incular_gestures::compute_hit_slop(kind, settings);
                        ExplicitScrollbarPress::Track {
                            render,
                            start: point,
                            kind,
                            slop_squared: slop * slop,
                            deadline: Some(now + incular_gestures::constants::PRESS_TIMEOUT),
                        }
                    }
                };
                self.input.explicit_scrollbar_press = Some(press);
                true
            }
            PointerPhase::Move if hover => self.explicit_scrollbar_hover_with_hit(point, kind, hit),
            PointerPhase::Exit => self.exit_explicit_scrollbar_hover(),
            _ => false,
        }
    }

    /// Updates explicit scrollbar hover without creating or owning a contact.
    #[doc(hidden)]
    pub fn explicit_scrollbar_hover_with_hit(
        &mut self,
        point: Offset,
        kind: PointerDeviceKind,
        hit: &PointerHitTest,
    ) -> bool {
        if kind != PointerDeviceKind::Mouse {
            return false;
        }
        let found = self.explicit_scrollbar_on_path(point, hit, |bar, size, local| {
            bar.over_scrollbar(size, local, kind, true).then_some(())
        });
        let next = found.map(|(id, _, ())| id);
        let changed = if self.input.explicit_scrollbar_hover == next {
            false
        } else {
            self.exit_explicit_scrollbar_hover()
        };
        if let Some(render) = next
            && let Some((scrollbar, _)) = self.explicit_scrollbar_mut(render)
        {
            // Scroll end can arm a new timer while the mouse stays inside
            // this scrollbar. Every real hover sample must cancel it.
            scrollbar.hold_hover();
            self.input.explicit_scrollbar_hover = Some(render);
            return true;
        }
        changed
    }

    fn exit_explicit_scrollbar_hover(&mut self) -> bool {
        if let Some(render) = self.input.explicit_scrollbar_hover.take()
            && let Some((scrollbar, _)) = self.explicit_scrollbar_mut(render)
        {
            scrollbar.pointer_exit();
            return true;
        }
        false
    }

    pub(super) fn clear_explicit_scrollbar_input(&mut self) {
        self.exit_explicit_scrollbar_hover();
        if let Some(ExplicitScrollbarPress::Thumb(render)) =
            self.input.explicit_scrollbar_press.take()
            && let Some((scrollbar, _)) = self.explicit_scrollbar_mut(render)
        {
            scrollbar.pointer_cancel();
        }
    }

    pub(super) fn forget_explicit_scrollbar(&mut self, render: RenderObjectId) {
        if self.input.explicit_scrollbar_hover == Some(render) {
            self.input.explicit_scrollbar_hover = None;
        }
        if self
            .input
            .explicit_scrollbar_press
            .is_some_and(|press| press.render() == render)
            && let Some(ExplicitScrollbarPress::Thumb(_)) =
                self.input.explicit_scrollbar_press.take()
            && let Some((scrollbar, _)) = self.explicit_scrollbar_mut(render)
        {
            scrollbar.pointer_cancel();
        }
    }
}
