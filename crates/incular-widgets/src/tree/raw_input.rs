//! Retained routing for raw pointer widgets.

use crate::gestures::HitTestBehavior;
use incular_core::PointerPhase;
use incular_gestures::{
    ErasedGestureRecognizerFactory, GestureDecision, MouseCursor, PointerDeviceKind,
    RawPointerEvent, RoutedPointerEvent,
};

use crate::raw_input::{
    ListenerCallbacks, MouseRegionCallbacks, MouseRegionDiagnostics, PointerListenerDiagnostics,
    RawGestureDetectorDiagnostics, RawInputKind, TapRegionCallbacks, TapRegionGroupId,
    TapRegionRouteCurrent, WindowInteraction,
};

use super::painting::MouseHit;
use super::*;

#[derive(Clone)]
struct TapRegistration<'a> {
    id: ElementId,
    group_id: Option<&'a TapRegionGroupId>,
    callbacks: &'a TapRegionCallbacks,
    report_outside: bool,
    consume_outside_taps: bool,
}

#[derive(Default)]
struct TapRegionDelivery {
    consumed_by: Option<ElementId>,
    notified: bool,
}

enum MouseTransitionCallback {
    Region(Rc<dyn Fn(RawPointerEvent)>),
    Span(Arc<dyn Fn(RawPointerEvent) + Send + Sync>),
}

impl MouseTransitionCallback {
    fn call(self, event: RawPointerEvent) {
        match self {
            Self::Region(callback) => callback(event),
            Self::Span(callback) => callback(event),
        }
    }
}

#[derive(Clone, Copy)]
struct RawGestureDeadline {
    when: Instant,
    key: GestureArenaKey,
    member: GestureArenaMember,
    element: ElementId,
    recognizer: TypeId,
    pointer: u64,
}

impl WidgetTree {
    pub(super) fn dispatch_raw_trackpad_gesture(&self, position: Offset, event: TrackpadGesture) {
        for callback in self
            .listener_ids(&self.raw_hit_elements(position))
            .into_iter()
            .filter_map(|id| self.listener_callbacks(id))
            .filter_map(|callbacks| callbacks.on_trackpad_gesture)
        {
            callback(event);
        }
    }

    /// Pointer-routing table for this retained window. Its observers receive
    /// raw events after hit-path listeners and before the recognizer arena.
    #[must_use]
    pub fn pointer_router(&self) -> incular_gestures::PointerRouter {
        self.input
            .pointer_router
            .get_or_init(incular_gestures::PointerRouter::new)
            .clone()
    }

    fn route_pointer(&self, event: RawPointerEvent) {
        if let Some(router) = self.input.pointer_router.get() {
            router.route(event);
        }
    }

    /// Dispatches one metadata-rich pointer event through the standalone
    /// retained window.
    pub fn dispatch_raw_pointer(&mut self, event: RawPointerEvent) -> Option<ElementId> {
        self.dispatch_raw_pointer_in_window(0, event)
    }

    /// Dispatches raw listeners, mouse annotations, tap-region boundaries,
    /// and raw recognizers in one retained window. The return value is only a
    /// target that intentionally consumes ordinary runtime pointer fallback;
    /// Listener and MouseRegion callbacks never suppress buttons or text.
    pub fn dispatch_raw_pointer_in_window(
        &mut self,
        window: u64,
        event: RawPointerEvent,
    ) -> Option<ElementId> {
        let hit = if matches!(event.phase, PointerPhase::Enter | PointerPhase::Exit) {
            PointerHitTest::default()
        } else {
            self.pointer_hit_test(event.position)
        };
        let target = self.dispatch_raw_pointer_with_hit(window, event, &hit);
        self.settle_uncontested_raw_arena(window, event);
        target
    }

    /// [`Self::dispatch_raw_pointer_in_window`] over a hit test the caller
    /// already ran at `event.position`, so the runtime can reuse it for
    /// text editing and buttons. Enter and exit events ignore `hit`.
    pub fn dispatch_raw_pointer_with_hit(
        &mut self,
        window: u64,
        event: RawPointerEvent,
        hit: &PointerHitTest,
    ) -> Option<ElementId> {
        self.dispatch_raw_pointer_with_motion_source(window, event, hit, false)
    }

    /// Framework input from a physical packet includes its measured delta.
    #[doc(hidden)]
    pub fn dispatch_raw_pointer_with_motion_source(
        &mut self,
        window: u64,
        mut event: RawPointerEvent,
        hit: &PointerHitTest,
        measured_delta: bool,
    ) -> Option<ElementId> {
        self.pump_raw_gesture_timers(event.time);
        let key = GestureArenaKey::pointer_device(window, event.device, event.pointer);
        if event.phase == PointerPhase::Cancel
            || (event.phase == PointerPhase::Up && event.buttons == 0)
        {
            self.release_mounted_tap_contact(key);
        }
        // Flutter `PointerEvent.delta`: movement since this pointer's
        // previous event; a press starts from rest.
        if !measured_delta {
            event.delta = match event.phase {
                PointerPhase::Down | PointerPhase::Enter | PointerPhase::Exit => Offset::ZERO,
                PointerPhase::Move | PointerPhase::Up | PointerPhase::Cancel => self
                    .input
                    .raw_pointer_positions
                    .get(&key)
                    .map_or(Offset::ZERO, |previous| event.position - *previous),
            };
        }
        let event = event.in_global_coordinates();
        match event.phase {
            PointerPhase::Exit | PointerPhase::Cancel => {
                self.input.raw_pointer_positions.remove(&key);
            }
            PointerPhase::Down | PointerPhase::Move | PointerPhase::Up | PointerPhase::Enter => {
                self.input.raw_pointer_positions.insert(key, event.position);
            }
        }
        self.dispatch_mouse_regions(window, event, hit, true);
        if matches!(event.phase, PointerPhase::Enter | PointerPhase::Exit) {
            self.route_pointer(event);
            return None;
        }
        let captured_tap_path = if event.phase == PointerPhase::Up {
            self.input.raw_pointer_routes.get_mut(&key).map(|route| {
                if event.buttons == 0 {
                    std::mem::take(&mut route.tap_path)
                } else {
                    route.tap_path.clone()
                }
            })
        } else {
            None
        };
        self.dispatch_listeners(key, event, hit);
        self.route_pointer(event);
        if event.phase == PointerPhase::Down {
            self.notify_tooltips_of_pointer_down(event);
        }

        // GestureBinding sends up through the down entry. Classify using
        // that path but deliver the original up event and its position.
        let tap_hit = if event.phase == PointerPhase::Up {
            captured_tap_path.as_deref().unwrap_or_default()
        } else {
            hit.raw()
        };
        let tap_target = self.dispatch_tap_regions(event, tap_hit);
        if let Some(target) = tap_target {
            self.cancel_raw_gesture_stream(key, true);
            self.input.consumed_tap_pointers.insert(key);
            return Some(target);
        }
        if self.input.consumed_tap_pointers.contains(&key) {
            let last_button_up = event.phase == PointerPhase::Up && event.buttons == 0;
            if event.phase == PointerPhase::Cancel || last_button_up {
                self.input.consumed_tap_pointers.remove(&key);
            }
            return None;
        }
        self.dispatch_raw_gesture_stream(key, event, hit.raw())
    }

    /// Called after the sample has reached both raw and ordinary routes.
    /// Flutter defers default acceptance until the rest of the dispatch
    /// has run; in particular, another contender may still join on down.
    #[doc(hidden)]
    pub fn settle_uncontested_raw_arena(&mut self, window: u64, event: RawPointerEvent) {
        if !matches!(event.phase, PointerPhase::Down | PointerPhase::Move) {
            return;
        }
        let key = GestureArenaKey::pointer_device(window, event.device, event.pointer);
        let Some(raw) = self.input.raw_gesture_streams.get_mut(&key) else {
            return;
        };
        if let Some(eager) = raw.eager_down.take() {
            // Flutter remembers the first early acceptance while the arena
            // is open, then resolves it after all Down contenders join.
            let (member, action) = *eager;
            self.accept_raw_gesture_action(key, member, action);
            return;
        }
        let Some(winner) = self.input.gesture_arena.sole_pending_member(key) else {
            return;
        };
        let Some(member) = raw.members.iter().find(|member| member.member == winner) else {
            return;
        };
        let eligible = self
            .input
            .raw_recognizers
            .get(&member.element)
            .and_then(|recognizers| recognizers.get(&member.type_id))
            .is_some_and(|recognizer| recognizer.can_win_uncontested(event.pointer));
        if eligible {
            let entries = self.input.gesture_arena.accept(key, winner);
            self.apply_arena_entries(key, entries);
            self.dispatch_raw_gesture_action(
                key,
                winner,
                GestureAction::ArenaAccepted {
                    pointer: event.pointer,
                },
            );
        }
    }

    fn raw_gesture_deadlines(&self) -> impl Iterator<Item = RawGestureDeadline> + '_ {
        self.input
            .raw_gesture_streams
            .iter()
            .flat_map(move |(&key, stream)| {
                stream.members.iter().filter_map(move |member| {
                    let incular_gestures::GestureArenaSource::Pointer { pointer, .. } = key.source
                    else {
                        return None;
                    };
                    if member.cancelled {
                        return None;
                    }
                    let recognizer = self
                        .input
                        .raw_recognizers
                        .get(&member.element)?
                        .get(&member.type_id)?;
                    let when = recognizer.raw_deadline(pointer)?;
                    Some(RawGestureDeadline {
                        when,
                        key,
                        member: member.member,
                        element: member.element,
                        recognizer: member.type_id,
                        pointer,
                    })
                })
            })
    }

    pub(super) fn pump_raw_gesture_timers(&mut self, now: Instant) -> bool {
        if self.input.raw_gesture_streams.is_empty() {
            return false;
        }
        let mut due: Vec<_> = self
            .raw_gesture_deadlines()
            .filter(|deadline| deadline.when <= now)
            .collect();
        // A delayed frame may cover more than one deadline. Visiting in hit
        // order could give a later hold priority over an earlier tap.
        due.compact_sort_by_key(|deadline| deadline.when);
        let mut previous_cutoff = None;
        for RawGestureDeadline {
            when,
            key,
            member,
            element,
            recognizer,
            pointer,
        } in due
        {
            // Raw factories and mounted GestureDetectors share an arena.
            // Deliver strictly earlier mounted timers before this one. On
            // a tie, raw contenders registered during hit routing first
            // (for example a platform-view child and its parent hold).
            if previous_cutoff != Some(when) {
                if let Some(earlier) = when.checked_sub(std::time::Duration::from_nanos(1)) {
                    self.pump_mounted_pointer_timers(earlier);
                }
                previous_cutoff = Some(when);
            }
            let disposition = self.input.gesture_arena.disposition(key, member);
            if !matches!(
                disposition,
                Some(GestureDisposition::Pending | GestureDisposition::Accepted)
            ) {
                continue;
            }
            let Some(recognizer) = self
                .input
                .raw_recognizers
                .get_mut(&element)
                .and_then(|recognizers| recognizers.get_mut(&recognizer))
            else {
                continue;
            };
            if recognizer
                .raw_deadline(pointer)
                .is_none_or(|deadline| deadline > when)
            {
                continue;
            }
            match recognizer.poll_raw(pointer, when) {
                GestureDecision::Accept(action) => {
                    self.accept_raw_gesture_action(key, member, action);
                }
                GestureDecision::Reject | GestureDecision::Cancelled
                    if disposition == Some(GestureDisposition::Pending) =>
                {
                    self.input.gesture_arena.reject(key, member);
                    self.apply_arena_entries(key, self.input.gesture_arena.entries(key));
                }
                GestureDecision::Cancelled => recognizer.cancel_pointer(pointer),
                GestureDecision::Pending | GestureDecision::Reject => {}
            }
        }
        self.raw_gesture_deadlines().next().is_some()
    }

    /// Whether the normalized event belongs to a captured contact, even if
    /// the host omitted pressed-button bits from a touch move.
    #[doc(hidden)]
    #[must_use]
    pub fn has_raw_pointer_contact(&self, window: u64, event: RawPointerEvent) -> bool {
        self.input
            .raw_pointer_routes
            .contains_key(&GestureArenaKey::pointer_device(
                window,
                event.device,
                event.pointer,
            ))
    }

    /// Whether a consuming tap region owns this pointer rather than an
    /// arena participant that still has to compete with ordinary recognizers.
    #[doc(hidden)]
    pub fn tap_region_owns_pointer(&self, window: u64, event: RawPointerEvent) -> bool {
        let key = GestureArenaKey::pointer_device(window, event.device, event.pointer);
        self.input.consumed_tap_pointers.contains(&key)
    }

    pub(super) fn raw_gesture_contests_pointer(&self, key: GestureArenaKey) -> bool {
        self.input
            .raw_gesture_streams
            .get(&key)
            .is_some_and(|active| {
                active.members.iter().any(|member| {
                    matches!(
                        self.input.gesture_arena.disposition(key, member.member),
                        Some(GestureDisposition::Pending | GestureDisposition::Accepted)
                    )
                })
            })
    }

    /// Seeds a host-positioned hover device without dispatching a mouse
    /// move to regions, listeners, or recognizers.
    #[doc(hidden)]
    pub fn add_positioned_hover_device(
        &mut self,
        window: u64,
        event: RawPointerEvent,
        hit: &PointerHitTest,
    ) {
        let key = GestureArenaKey::pointer_device(window, event.device, event.pointer);
        self.input.raw_pointer_positions.insert(key, event.position);
        self.dispatch_mouse_regions(window, event, hit, false);
    }

    /// Changes when hit-test properties change without moving a pointer.
    #[doc(hidden)]
    #[must_use]
    pub fn hover_hit_revision(&self) -> u64 {
        self.input.hover_hit_revision
    }

    /// Re-evaluates mouse-region and focus-behavior hover for a pointer that
    /// has not moved, after layout or scrolling moved content under it
    /// (Flutter's `MouseTracker.updateAllDevices`). Only enter and exit
    /// callbacks run: nothing hovered moved relative to the pointer, so no
    /// hover or listener event is sent. `event` is the device's latest
    /// sample and `hit` a hit test at its position.
    pub fn refresh_mouse_hover_in_window(
        &mut self,
        window: u64,
        event: RawPointerEvent,
        hit: &PointerHitTest,
    ) {
        if matches!(event.phase, PointerPhase::Enter | PointerPhase::Exit) {
            return;
        }
        self.dispatch_mouse_regions(window, event, hit, false);
    }

    /// Returns the cursor selected by the current raw hit route. A deferred
    /// cursor continues behind translucent/deferred regions, just as Flutter
    /// does for `MouseRegion` annotations.
    #[must_use]
    pub fn mouse_cursor_at(&self, point: Offset) -> MouseCursor {
        self.mouse_cursor_for_hit(&self.pointer_hit_test(point))
    }

    /// [`Self::mouse_cursor_at`] for a hit test the caller already ran.
    #[must_use]
    pub fn mouse_cursor_for_hit(&self, hit: &PointerHitTest) -> MouseCursor {
        let raw = hit
            .mouse_hits()
            .filter_map(|entry| match entry {
                MouseHit::Region(id) => self.cursor_for_raw_input(id),
                MouseHit::Span(span) => span.span.annotation().map(|annotation| annotation.cursor),
            })
            .find(|cursor| *cursor != MouseCursor::Defer)
            .unwrap_or(MouseCursor::Defer);
        if raw != MouseCursor::Defer {
            return raw;
        }

        let Some(render) = hit.target() else {
            return MouseCursor::Defer;
        };
        let Some(mut element) = self.element_for_render(render) else {
            return MouseCursor::Defer;
        };
        loop {
            if let Some(WidgetKind::Button(spec)) = self
                .elements
                .get(element.0)
                .map(|entry| entry.widget.kind())
                && spec.mouse_cursor != MouseCursor::Defer
            {
                return spec.mouse_cursor;
            }
            if let Some(WidgetKind::TextField(spec)) = self
                .elements
                .get(element.0)
                .map(|entry| entry.widget.kind())
                && spec.effective_mouse_cursor() != MouseCursor::Defer
            {
                return spec.effective_mouse_cursor();
            }
            let Some(parent) = self.parent(element) else {
                return MouseCursor::Defer;
            };
            element = parent;
        }
    }

    fn cursor_for_raw_input(&self, element: ElementId) -> Option<MouseCursor> {
        let entry = self.elements.get(element.0)?;
        match entry.widget.kind() {
            WidgetKind::TextField(spec) => return Some(spec.effective_mouse_cursor()),
            // Hit testing adds plain Text only when a selection boundary
            // accepts it. Nonselectable labels never install a cursor.
            WidgetKind::Text { .. } => {
                return Some(
                    entry
                        .render_context
                        .read::<crate::environment::DefaultSelectionData>()
                        .and_then(|style| style.mouse_cursor)
                        .unwrap_or(MouseCursor::Text),
                );
            }
            _ => {}
        }
        match self.raw_input_kind(element)? {
            RawInputKind::MouseRegion { cursor, .. } => Some(*cursor),
            RawInputKind::WindowResizeRegion { direction } => Some(match direction {
                incular_core::WindowResizeDirection::East
                | incular_core::WindowResizeDirection::West => MouseCursor::ResizeHorizontal,
                incular_core::WindowResizeDirection::North
                | incular_core::WindowResizeDirection::South => MouseCursor::ResizeVertical,
                incular_core::WindowResizeDirection::NorthWest
                | incular_core::WindowResizeDirection::SouthEast => {
                    MouseCursor::ResizeUpLeftDownRight
                }
                incular_core::WindowResizeDirection::NorthEast
                | incular_core::WindowResizeDirection::SouthWest => {
                    MouseCursor::ResizeUpRightDownLeft
                }
            }),
            _ => None,
        }
    }

    #[must_use]
    pub fn cursor_at(&self, point: Offset) -> MouseCursor {
        self.mouse_cursor_at(point)
    }

    /// Whether a tap at `point` belongs to an enabled text-field tap-region
    /// group. Runtime focus fallback uses this to keep the current editor
    /// focused while a spinner, clear button, or other grouped control is
    /// pressed.
    #[must_use]
    pub fn preserves_text_field_focus(&self, point: Offset) -> bool {
        self.preserves_text_field_focus_with_hit(&self.pointer_hit_test(point))
    }

    #[doc(hidden)]
    #[must_use]
    pub fn preserves_text_field_focus_with_hit(&self, hit: &PointerHitTest) -> bool {
        hit.raw().iter().copied().any(|id| {
            matches!(
                self.raw_input_kind(id),
                Some(RawInputKind::TextFieldTapRegion { enabled: true, .. })
            )
        })
    }

    /// Returns the group of an existing editor element.
    #[must_use]
    pub fn text_field_group_id(&self, editor: ElementId) -> Option<&crate::TapRegionGroupId> {
        let WidgetKind::TextField(spec) = self.elements.get(editor.0)?.widget.kind() else {
            return None;
        };
        Some(&spec.group_id)
    }

    fn hit_editable_groups<'a>(
        &'a self,
        hit: &'a PointerHitTest,
    ) -> impl Iterator<Item = (Option<ElementId>, &'a crate::TapRegionGroupId)> + 'a {
        let field = self.text_field_for_hit(hit).and_then(|editor| {
            self.text_field_group_id(editor)
                .map(|id| (self.nearest_tap_surface(editor), id))
        });
        field
            .into_iter()
            .chain(hit.raw().iter().copied().filter_map(|element| {
                match self.raw_input_kind(element)? {
                    RawInputKind::TextFieldTapRegion {
                        enabled: true,
                        group_id,
                        ..
                    } => Some((self.nearest_tap_surface(element), group_id)),
                    RawInputKind::TapRegion {
                        enabled: true,
                        group_id: Some(group_id),
                        ..
                    } => self
                        .nearest_tap_surface(element)
                        .map(|surface| (Some(surface), group_id)),
                    _ => None,
                }
            }))
    }

    /// True when a hit belongs to this particular editor's tap group.
    #[doc(hidden)]
    #[must_use]
    pub fn preserves_editable_group_with_hit(
        &self,
        editor: ElementId,
        hit: &PointerHitTest,
    ) -> bool {
        let Some(group) = self.text_field_group_id(editor) else {
            return false;
        };
        let surface = self.nearest_tap_surface(editor);
        self.hit_editable_groups(hit)
            .any(|(hit_surface, hit_group)| hit_surface == surface && hit_group == group)
    }

    /// Retains an outside press's editor on the same raw contact that
    /// owns the matching release. Focus can change while it is held.
    #[doc(hidden)]
    pub fn remember_editable_outside_press(
        &mut self,
        window: u64,
        event: RawPointerEvent,
        editor: ElementId,
    ) {
        let key = GestureArenaKey::pointer_device(window, event.device, event.pointer);
        if let Some(route) = self.input.raw_pointer_routes.get_mut(&key) {
            route.editable_outside_owner = Some(editor);
        }
    }

    #[doc(hidden)]
    pub fn take_editable_outside_press(
        &mut self,
        window: u64,
        event: RawPointerEvent,
    ) -> Option<ElementId> {
        let key = GestureArenaKey::pointer_device(window, event.device, event.pointer);
        self.input
            .raw_pointer_routes
            .get_mut(&key)?
            .editable_outside_owner
            .take()
    }

    /// Dispatches a tap-outside notification to the editor identified
    /// when the pointer went down. A stale element does not receive it.
    #[doc(hidden)]
    pub fn dispatch_editable_tap_outside(&self, editor: ElementId, event: RawPointerEvent) -> bool {
        let Some(WidgetKind::TextField(spec)) = self
            .elements
            .get(editor.0)
            .map(|element| element.widget.kind())
        else {
            return false;
        };
        let callback = match event.phase {
            PointerPhase::Down => spec.on_tap_outside.as_ref(),
            PointerPhase::Up => spec.on_tap_up_outside.as_ref(),
            _ => None,
        };
        if let Some(callback) = callback {
            callback(event);
            return true;
        }
        let focus = self.focus_node_at(editor);
        let result = match event.phase {
            PointerPhase::Down => self.invoke_action_at(
                editor,
                &incular_gestures::Intent::<crate::EditableTextTapOutsideIntent>::new(
                    crate::EditableTextTapOutsideIntent::for_event(focus, event),
                ),
            ),
            PointerPhase::Up => self.invoke_action_at(
                editor,
                &incular_gestures::Intent::<crate::EditableTextTapUpOutsideIntent>::new(
                    crate::EditableTextTapUpOutsideIntent::for_event(focus, event),
                ),
            ),
            _ => return false,
        };
        result == Some(incular_gestures::ActionResult::Handled)
    }

    /// Returns the deepest/frontmost custom-chrome interaction annotation at
    /// `point`. Interactive descendants are resolved separately by Runtime and
    /// take precedence before this annotation is acted upon.
    #[doc(hidden)]
    #[must_use]
    pub fn window_interaction_at(&self, point: Offset) -> Option<(ElementId, WindowInteraction)> {
        self.window_interaction_with_hit(&self.pointer_hit_test(point))
    }

    #[doc(hidden)]
    #[must_use]
    pub fn window_interaction_with_hit(
        &self,
        hit: &PointerHitTest,
    ) -> Option<(ElementId, WindowInteraction)> {
        hit.raw().iter().copied().find_map(|id| {
            let interaction = match self.raw_input_kind(id)? {
                RawInputKind::WindowDragRegion => WindowInteraction::Move,
                RawInputKind::WindowResizeRegion { direction } => {
                    WindowInteraction::Resize(*direction)
                }
                _ => return None,
            };
            (!self.window_interaction_blocked_by_descendant(id, hit.target()))
                .then_some((id, interaction))
        })
    }

    fn window_interaction_blocked_by_descendant(
        &self,
        region: ElementId,
        target: Option<RenderObjectId>,
    ) -> bool {
        let Some(mut current) = target.and_then(|render| self.element_for_render(render)) else {
            return true;
        };
        loop {
            if current == region {
                return false;
            }
            let Some(element) = self.elements.get(current.0) else {
                return true;
            };
            if window_chrome_blocks_at(element.widget.kind()) {
                return true;
            }
            let Some(parent) = element.parent else {
                // The raw annotation is not an ancestor of the visual target;
                // another frontmost branch owns the press.
                return true;
            };
            current = parent;
        }
    }

    pub(super) fn active_gesture_factories(
        &self,
        element: ElementId,
    ) -> Option<&[ErasedGestureRecognizerFactory]> {
        self.input
            .layout_gesture_factories
            .get(&element)
            .map(Vec::as_slice)
            .or_else(|| {
                self.raw_input_kind(element)
                    .and_then(RawInputKind::factory_map)
            })
    }

    pub(super) fn apply_layout_gesture_replacement(
        &mut self,
        replacement: super::context::RawGestureLayoutReplacement,
    ) {
        let element = replacement.detector;
        if self
            .raw_input_kind(element)
            .and_then(RawInputKind::factory_map)
            .is_none()
        {
            return;
        }
        self.sync_raw_gesture_factories(element, Some(replacement.factories.clone()));
        self.input
            .layout_gesture_factories
            .insert(element, replacement.factories);
        if let Some(render) = self.render_id(element) {
            self.mark_render_semantics(render, SemanticsDirty::Subtree);
        }
    }

    pub(super) fn sync_raw_input_state(&mut self, element: ElementId) {
        self.input.layout_gesture_factories.remove(&element);
        let factories = self.raw_gesture_factories(element);
        self.sync_raw_gesture_factories(element, factories);
    }

    /// [`Self::sync_raw_input_state`] for an element just mounted, which has
    /// no recognizers or streams of an earlier factory map to end.
    pub(super) fn mount_raw_input_state(&mut self, element: ElementId) {
        if let Some(factories) = self.raw_gesture_factories(element) {
            self.sync_raw_gesture_factories(element, Some(factories));
        }
    }

    #[inline]
    fn raw_gesture_factories(
        &self,
        element: ElementId,
    ) -> Option<Vec<ErasedGestureRecognizerFactory>> {
        self.raw_input_kind(element)
            .and_then(RawInputKind::factory_map)
            .map(ToOwned::to_owned)
    }

    fn sync_raw_gesture_factories(
        &mut self,
        element: ElementId,
        factories: Option<Vec<ErasedGestureRecognizerFactory>>,
    ) {
        let Some(factories) = factories else {
            self.cancel_raw_streams_for_element(element);
            if let Some(mut recognizers) = self.input.raw_recognizers.remove(&element) {
                for recognizer in recognizers.values_mut() {
                    recognizer.dispose();
                }
            }
            return;
        };

        let next_types = factories
            .iter()
            .map(ErasedGestureRecognizerFactory::type_id)
            .collect::<FastHashSet<_>>();
        let streams_with_removed_recognizers = self
            .input
            .raw_gesture_streams
            .iter()
            .filter(|(_, active)| {
                active.members.iter().any(|member| {
                    member.element == element && !next_types.contains(&member.type_id)
                })
            })
            .map(|(key, _)| *key)
            .collect::<Vec<_>>();
        for key in streams_with_removed_recognizers {
            self.retire_removed_raw_members(key, element, &next_types);
        }

        let mut previous = self
            .input
            .raw_recognizers
            .remove(&element)
            .unwrap_or_default();
        let mut next = FastHashMap::default();
        let mut seen = FastHashSet::default();
        for factory in factories {
            if !seen.insert(factory.type_id()) {
                continue;
            }
            let type_id = factory.type_id();
            let mut recognizer = previous
                .remove(&type_id)
                .unwrap_or_else(|| factory.create());
            if factory.initialize(recognizer.as_mut()).is_ok() {
                next.insert(type_id, recognizer);
            } else {
                recognizer.dispose();
            }
        }
        for recognizer in previous.values_mut() {
            recognizer.dispose();
        }
        self.input.raw_recognizers.insert(element, next);
    }

    // Updating a factory map disposes only the recognizers that left it.
    // An existing winner or contender must keep its event route, including
    // a recognizer on the same element with a different factory type.
    fn retire_removed_raw_members(
        &mut self,
        key: GestureArenaKey,
        element: ElementId,
        next_types: &FastHashSet<std::any::TypeId>,
    ) {
        let Some(active) = self.input.raw_gesture_streams.get_mut(&key) else {
            return;
        };
        let mut recognizers = self.input.raw_recognizers.get_mut(&element);
        let arena = &mut self.input.gesture_arena;
        let eager = active.eager_down.as_ref().map(|entry| entry.0);
        let mut retired_eager = false;
        active.members.retain(|member| {
            if member.element != element || next_types.contains(&member.type_id) {
                return true;
            }
            retired_eager |= eager == Some(member.member);
            let was_pending =
                arena.disposition(key, member.member) == Some(GestureDisposition::Pending);
            // Reject only a pending entry; disposing a winner does not revive
            // candidates already rejected by its win.
            arena.reject(key, member.member);
            if !member.cancelled
                && let Some(recognizer) = recognizers
                    .as_deref_mut()
                    .and_then(|recognizers| recognizers.get_mut(&member.type_id))
            {
                match key.source {
                    incular_gestures::GestureArenaSource::Pointer { pointer, .. } => {
                        if was_pending {
                            recognizer.reject_pointer(pointer);
                        } else {
                            recognizer.cancel_pointer(pointer);
                        }
                    }
                    _ => recognizer.cancel(),
                }
            }
            false
        });
        if retired_eager {
            active.eager_down = None;
        }
        if active.members.is_empty() {
            self.remove_raw_gesture_stream(key);
        }
    }

    fn raw_input_kind(&self, element: ElementId) -> Option<&RawInputKind> {
        match self.elements.get(element.0)?.widget.kind() {
            WidgetKind::RawInput { kind, .. } => Some(kind),
            _ => None,
        }
    }

    /// Diagnostics for a mounted raw pointer listener and its live geometry.
    #[must_use]
    pub fn pointer_listener_diagnostics(
        &self,
        element: ElementId,
    ) -> Option<PointerListenerDiagnostics> {
        let RawInputKind::Listener {
            callbacks,
            behavior,
            on_routed_pointer,
        } = self.raw_input_kind(element)?
        else {
            return None;
        };
        let render = self.renders.get(self.render_id(element)?.0)?;
        let mut diagnostics = PointerListenerDiagnostics::for_listener(
            callbacks,
            *behavior,
            on_routed_pointer.is_some(),
        );
        diagnostics.parent_offset = render.parent.map(|_| render.offset);
        diagnostics.constraints = render.constraints;
        diagnostics.size = render.constraints.map(|_| render.size);
        Some(diagnostics)
    }

    /// Diagnostics for a mounted mouse region and its live geometry.
    #[must_use]
    pub fn mouse_region_diagnostics(&self, element: ElementId) -> Option<MouseRegionDiagnostics> {
        let RawInputKind::MouseRegion {
            callbacks,
            cursor,
            opaque,
            behavior,
            ..
        } = self.raw_input_kind(element)?
        else {
            return None;
        };
        let render = self.renders.get(self.render_id(element)?.0)?;
        let mut diagnostics =
            MouseRegionDiagnostics::for_region(callbacks, *behavior, *cursor, *opaque);
        diagnostics.parent_offset = render.parent.map(|_| render.offset);
        diagnostics.constraints = render.constraints;
        diagnostics.size = render.constraints.map(|_| render.size);
        Some(diagnostics)
    }

    /// Reads live recognizers and diagnostic policy without entering their
    /// pointer arena or invoking callbacks.
    #[must_use]
    pub fn raw_gesture_detector_diagnostics(
        &self,
        element: ElementId,
    ) -> Option<RawGestureDetectorDiagnostics> {
        let RawInputKind::RawGestureDetector {
            semantics,
            behavior,
            behavior_explicit,
            exclude_from_semantics,
            ..
        } = self.raw_input_kind(element)?
        else {
            return None;
        };
        let recognizers = self.input.raw_recognizers.get(&element);
        let names = self
            .active_gesture_factories(element)?
            .iter()
            .filter_map(|factory| {
                recognizers?
                    .get(&factory.type_id())
                    .map(|recognizer| recognizer.debug_description())
            })
            .collect();
        Some(RawGestureDetectorDiagnostics {
            recognizers: names,
            semantics_override: semantics.is_some(),
            exclude_from_semantics: *exclude_from_semantics,
            explicit_behavior: behavior_explicit.then_some(*behavior),
        })
    }

    pub(super) fn listener_callbacks(&self, element: ElementId) -> Option<ListenerCallbacks> {
        match self.raw_input_kind(element)? {
            RawInputKind::Listener { callbacks, .. } => Some(callbacks.clone()),
            _ => None,
        }
    }

    /// The focus behavior carried by a detector element, if any. Hover
    /// tracking resolves these through the same hit sets as mouse
    /// regions so both lifecycles share one map and one diff.
    fn focus_behavior_for(
        &self,
        element: ElementId,
    ) -> Option<std::rc::Rc<incular_gestures::FocusBehavior>> {
        match self
            .elements
            .get(element.0)
            .map(|element| element.widget.kind())
        {
            Some(WidgetKind::Gesture { callbacks, .. }) => callbacks.focus_behavior.clone(),
            _ => None,
        }
    }

    /// Every detector element enclosing the point: detectors enter hit
    /// testing through hovered descendants, so climb from the deepest
    /// hit (raw hit lists only carry RawInput kinds). Nested detectors
    /// all appear; an absorbing overlay keeps the detector behind it
    /// out of the chain.
    fn focus_behavior_elements(&self, target: Option<RenderObjectId>) -> Vec<ElementId> {
        let mut tracked = Vec::new();
        let mut current = target.and_then(|render| self.element_for_render(render));
        while let Some(candidate) = current {
            if self.focus_behavior_for(candidate).is_some() {
                tracked.push(candidate);
            }
            current = self.parent(candidate);
        }
        tracked
    }

    fn mouse_region_config(
        &self,
        element: ElementId,
    ) -> Option<(
        MouseRegionCallbacks,
        MouseCursor,
        bool,
        Option<HitTestBehavior>,
    )> {
        match self.raw_input_kind(element)? {
            RawInputKind::MouseRegion {
                callbacks,
                cursor,
                opaque,
                behavior,
                ..
            } => Some((callbacks.clone(), *cursor, *opaque, *behavior)),
            _ => None,
        }
    }

    pub(super) fn listener_ids(&self, elements: &[ElementId]) -> Vec<ElementId> {
        // Most hit paths hold no Listener; allocate only for one that does.
        let mut out = Vec::new();
        for &id in elements {
            if !out.contains(&id)
                && matches!(self.raw_input_kind(id), Some(RawInputKind::Listener { .. }))
            {
                out.push(id);
            }
        }
        out
    }

    fn dispatch_listeners(
        &mut self,
        key: GestureArenaKey,
        event: RawPointerEvent,
        pointer_hit: &PointerHitTest,
    ) {
        let hit = pointer_hit.raw();
        let hover_event = event.phase == PointerPhase::Move
            && !event.down
            && !self.input.raw_pointer_routes.contains_key(&key);
        if event.phase == PointerPhase::Down && !self.input.raw_pointer_routes.contains_key(&key) {
            // Flutter retains both the recipient and its hit-test transform
            // for the contact. Layout or scrolling may move it afterwards.
            let listeners = self
                .listener_ids(hit)
                .into_iter()
                .map(|element| RawPointerRouteEntry {
                    element,
                    world_to_local: self
                        .render_id(element)
                        .and_then(|id| self.pointer_listener_mapping(id)),
                })
                .collect();
            let tap_path = if hit.iter().copied().any(|element| {
                matches!(
                    self.raw_input_kind(element),
                    Some(RawInputKind::TapRegionSurface)
                )
            }) {
                hit.to_vec()
            } else {
                Vec::new()
            };
            self.input.raw_pointer_routes.insert(
                key,
                RawPointerRoute {
                    listeners,
                    tap_path,
                    editable_outside_owner: None,
                },
            );
        }
        let finished;
        let route = match event.phase {
            PointerPhase::Cancel => {
                finished = self.input.raw_pointer_routes.remove(&key);
                finished.as_ref()
            }
            PointerPhase::Up if event.buttons == 0 => {
                finished = self.input.raw_pointer_routes.remove(&key);
                finished.as_ref()
            }
            PointerPhase::Down | PointerPhase::Move | PointerPhase::Up => {
                self.input.raw_pointer_routes.get(&key)
            }
            PointerPhase::Enter | PointerPhase::Exit => None,
        };
        let pick: ListenerCallbackSelector = match event.phase {
            PointerPhase::Down => |callbacks| &callbacks.on_pointer_down,
            PointerPhase::Move => |callbacks| &callbacks.on_pointer_move,
            PointerPhase::Up => |callbacks| &callbacks.on_pointer_up,
            PointerPhase::Cancel => |callbacks| &callbacks.on_pointer_cancel,
            PointerPhase::Enter | PointerPhase::Exit => return,
        };
        // Callbacks cannot reach the tree, so deliver while walking the
        // route instead of collecting the deliveries for every move first.
        for entry in route.into_iter().flat_map(|route| &route.listeners) {
            if let Some(callback) = self.listener_delivery(entry.element, pick) {
                callback.deliver(event, entry.world_to_local.clone());
            }
        }
        if hover_event {
            for (index, &id) in hit.iter().enumerate() {
                // The first occurrence of a listener on the path delivers.
                if hit[..index].contains(&id) {
                    continue;
                }
                if let Some(callback) =
                    self.listener_delivery(id, |callbacks| &callbacks.on_pointer_hover)
                {
                    callback.deliver(event, self.listener_hit_transform(id));
                }
            }
        }
    }

    /// Delivers the pointer signal innermost first, preserving device and time.
    pub(super) fn dispatch_pointer_signal(&self, event: RawPointerEvent) -> bool {
        let hit = self.pointer_hit_test(event.position);
        let listeners = self
            .listener_ids(hit.raw())
            .into_iter()
            .filter_map(|id| {
                Some((
                    id,
                    self.listener_delivery(id, |callbacks| &callbacks.on_pointer_signal)?,
                    self.listener_hit_transform(id),
                ))
            })
            .collect::<Vec<_>>();
        let delivered = !listeners.is_empty();
        for (id, callback, transform) in listeners {
            crate::raw_input::PointerSignalResolver::set_listener(Some(id));
            callback.deliver(event, transform);
        }
        crate::raw_input::PointerSignalResolver::set_listener(None);
        self.route_pointer(event);
        delivered
    }

    fn listener_delivery(
        &self,
        element: ElementId,
        pick: ListenerCallbackSelector,
    ) -> Option<ListenerDelivery> {
        let RawInputKind::Listener {
            callbacks,
            on_routed_pointer,
            ..
        } = self.raw_input_kind(element)?
        else {
            return None;
        };
        let phase = pick(callbacks).clone();
        if phase.is_none() && on_routed_pointer.is_none() {
            return None;
        }
        Some(ListenerDelivery {
            phase,
            routed: on_routed_pointer.clone(),
        })
    }

    fn listener_hit_transform(&self, element: ElementId) -> Option<PointerLocalTransform> {
        self.render_id(element)
            .and_then(|id| self.pointer_listener_mapping(id))
    }

    fn mouse_transition_callback(
        &self,
        entry: &MouseHoverEntry,
        entering: bool,
    ) -> Option<MouseTransitionCallback> {
        if let Some(span) = &entry.span {
            let annotation = span.annotation()?;
            return if entering {
                &annotation.on_enter
            } else {
                &annotation.on_exit
            }
            .as_ref()
            .cloned()
            .map(MouseTransitionCallback::Span);
        }
        let (callbacks, ..) = self.mouse_region_config(entry.element)?;
        if entering {
            callbacks.on_enter
        } else {
            callbacks.on_exit
        }
        .map(MouseTransitionCallback::Region)
    }

    /// Diffs the device's hovered regions against `hit` and runs their enter
    /// and exit callbacks; `send_hover` also delivers hover callbacks for a
    /// buttonless move.
    fn dispatch_mouse_regions(
        &mut self,
        window: u64,
        event: RawPointerEvent,
        hit: &PointerHitTest,
        send_hover: bool,
    ) {
        if !matches!(
            event.kind,
            PointerDeviceKind::Mouse
                | PointerDeviceKind::Trackpad
                | PointerDeviceKind::Stylus
                | PointerDeviceKind::InvertedStylus
        ) {
            // Flutter's MouseTracker ignores non-hover devices, but the
            // region itself still receives a buttonless PointerHoverEvent
            // (for example a synthetic touch hover outside active contact).
            let stream = GestureArenaKey::pointer_device(window, event.device, event.pointer);
            if send_hover
                && event.phase == PointerPhase::Move
                && !event.down
                && event.buttons == 0
                && !self.input.raw_pointer_routes.contains_key(&stream)
            {
                for &element in hit.raw() {
                    if let Some(callback) = self
                        .mouse_region_config(element)
                        .and_then(|(callbacks, ..)| callbacks.on_hover)
                    {
                        let transform = self
                            .render_id(element)
                            .and_then(|id| self.pointer_listener_mapping(id));
                        callback(localize_with_transform(transform.as_ref(), event));
                    }
                }
            }
            return;
        }
        let (device, pointer) = event.hover_device_identity();
        let key = GestureArenaKey::pointer_device(window, device, pointer);
        if event.phase == PointerPhase::Enter {
            // Winit's CursorEntered carries no position. Waiting for the first
            // CursorMoved avoids firing an enter callback for stale coordinates
            // from a previous surface visit.
            return;
        }
        // Mouse regions enter the hover sets directly; focus behaviors
        // join through their hovered descendants so nested detectors all
        // track without a second hover map.
        // The list the previous move replaced, emptied, so a steady hover
        // swaps two buffers instead of allocating one per move.
        let mut next = std::mem::take(&mut self.input.spare_mouse_hover);
        if event.phase != PointerPhase::Exit {
            next.extend(hit.mouse_hits().filter_map(|hit| {
                let (element, span) = match hit {
                    MouseHit::Region(element) => {
                        self.mouse_region_config(element)?;
                        (element, None)
                    }
                    MouseHit::Span(span) => (span.element, Some(span.span.clone())),
                };
                Some(MouseHoverEntry {
                    element,
                    world_to_local: self
                        .render_id(element)
                        .and_then(|id| self.pointer_listener_mapping(id)),
                    span,
                })
            }));
            for element in self.focus_behavior_elements(hit.target()) {
                if !next
                    .iter()
                    .any(|entry| entry.element == element && entry.span.is_none())
                {
                    next.push(MouseHoverEntry {
                        element,
                        world_to_local: None,
                        span: None,
                    });
                }
            }
        }
        let (previous, unused) = if next.is_empty() {
            (self.input.mouse_hover.remove(&key), Some(next))
        } else {
            (self.input.mouse_hover.insert(key, next), None)
        };
        let mut previous = previous.or(unused).unwrap_or_default();
        let next = self
            .input
            .mouse_hover
            .get(&key)
            .map_or(&[][..], Vec::as_slice);
        let exits = previous.iter().filter(|entry| {
            (entry.span.is_some() || self.elements.contains(entry.element.0))
                && !next.iter().any(|next| next.same_annotation(entry))
        });
        // Flutter sends exits in old hit-test order and enters in reverse
        // new order, so the outer region is entered before its inner one.
        let enters = next.iter().filter(|entry| {
            !previous
                .iter()
                .any(|previous| previous.same_annotation(entry))
        });
        let exit_callbacks = exits
            .clone()
            .filter_map(|entry| {
                self.mouse_transition_callback(entry, false)
                    .map(|callback| (callback, entry.world_to_local.as_ref()))
            })
            .collect::<Vec<_>>();
        let enter_callbacks = enters
            .clone()
            .rev()
            .filter_map(|entry| {
                self.mouse_transition_callback(entry, true)
                    .map(|callback| (callback, entry.world_to_local.as_ref()))
            })
            .collect::<Vec<_>>();
        let exit_behaviors = exits
            .filter(|entry| entry.span.is_none())
            .filter_map(|entry| self.focus_behavior_for(entry.element))
            .collect::<Vec<_>>();
        let enter_behaviors = enters
            .filter(|entry| entry.span.is_none())
            .filter_map(|entry| self.focus_behavior_for(entry.element))
            .collect::<Vec<_>>();
        for (callback, transform) in exit_callbacks {
            callback.call(localize_with_transform(transform, event.as_mouse_exit()));
        }
        for behavior in exit_behaviors {
            behavior.mouse_exit();
        }
        for (callback, transform) in enter_callbacks {
            callback.call(localize_with_transform(transform, event.as_mouse_enter()));
        }
        for behavior in enter_behaviors {
            behavior.mouse_enter();
        }
        if send_hover && event.phase == PointerPhase::Move && event.buttons == 0 {
            for entry in next.iter().filter(|entry| entry.span.is_none()) {
                if let Some(callback) = self
                    .mouse_region_config(entry.element)
                    .and_then(|(callbacks, ..)| callbacks.on_hover)
                {
                    callback(localize_with_transform(
                        entry.world_to_local.as_ref(),
                        event,
                    ));
                }
            }
        }
        previous.clear();
        self.input.spare_mouse_hover = previous;
    }

    fn tap_region_registrations(&self, surface: ElementId) -> Vec<TapRegistration<'_>> {
        self.tracked
            .tap_regions
            .iter()
            .filter_map(|&id| {
                let element = self.elements.get(id.0)?;
                let WidgetKind::RawInput { kind, .. } = element.widget.kind() else {
                    return None;
                };
                let (callbacks, group_id, consume_outside_taps) = match &**kind {
                    RawInputKind::TapRegion {
                        callbacks,
                        enabled: true,
                        group_id,
                        consume_outside_taps,
                        ..
                    } => (callbacks, group_id.as_ref(), *consume_outside_taps),
                    RawInputKind::TextFieldTapRegion {
                        callbacks,
                        enabled: true,
                        group_id,
                        consume_outside_taps,
                        ..
                    } => (callbacks, Some(group_id), *consume_outside_taps),
                    _ => return None,
                };
                if self.nearest_tap_surface(id) != Some(surface) {
                    return None;
                }
                // Like Flutter, a covered route is still in the registry
                // for hit groups and inside callbacks. Only outside phases
                // and their arena consumption depend on route currency.
                let report_outside = element
                    .build_context
                    .read::<TapRegionRouteCurrent>()
                    .is_none_or(|status| status.0);
                Some(TapRegistration {
                    id,
                    group_id,
                    callbacks,
                    report_outside,
                    consume_outside_taps,
                })
            })
            .collect()
    }

    fn nearest_tap_surface(&self, element: ElementId) -> Option<ElementId> {
        let mut current = self.parent(element);
        while let Some(id) = current {
            if matches!(
                self.raw_input_kind(id),
                Some(RawInputKind::TapRegionSurface)
            ) {
                return Some(id);
            }
            current = self.parent(id);
        }
        None
    }

    fn dispatch_tap_regions(&self, event: RawPointerEvent, hit: &[ElementId]) -> Option<ElementId> {
        if !matches!(event.phase, PointerPhase::Down | PointerPhase::Up) {
            return None;
        }
        // A surface classifies pointer down/up, not a primary-only tap
        // gesture. Keep the original button metadata for each callback.
        let mut consumed = None;
        for surface in hit.iter().copied().filter(|id| {
            matches!(
                self.raw_input_kind(*id),
                Some(RawInputKind::TapRegionSurface)
            )
        }) {
            let delivery = self.notify_tap_region_surface(surface, hit, event, true);
            consumed = consumed.or(delivery.consumed_by);
        }
        consumed
    }

    /// Mirrors the surface's accessibility listener. The notification is
    /// not an input stream: it cannot start gestures, reach pointer listeners,
    /// or consume the actual semantic action.
    #[doc(hidden)]
    pub fn notify_tap_regions_of_semantic_action(&self, bounds: Rect, time: Instant) -> bool {
        if self.tracked.tap_regions.is_empty() {
            return false;
        }
        let position = Offset::new(
            bounds.origin.x + bounds.size.width * 0.5,
            bounds.origin.y + bounds.size.height * 0.5,
        );
        let event = RawPointerEvent::new(
            0,
            0,
            PointerDeviceKind::Touch,
            incular_core::PRIMARY_POINTER_BUTTON,
            position,
            PointerPhase::Down,
            time,
        )
        .with_button(Some(incular_core::PRIMARY_POINTER_BUTTON));
        let mut notified = false;
        for &surface in &self.tracked.tap_region_surfaces {
            // Each surface listens independently. Start at that subtree,
            // not at the window hit route (an overlapping sibling may
            // otherwise drop the surface).
            if let Some(hit) = self.raw_hit_elements_within(surface, position)
                && hit.contains(&surface)
            {
                notified |= self
                    .notify_tap_region_surface(surface, &hit, event, false)
                    .notified;
            }
        }
        notified
    }

    fn notify_tap_region_surface(
        &self,
        surface: ElementId,
        hit: &[ElementId],
        event: RawPointerEvent,
        can_consume: bool,
    ) -> TapRegionDelivery {
        let down = event.phase == PointerPhase::Down;
        let registrations = self.tap_region_registrations(surface);
        let hit_groups = registrations
            .iter()
            .filter(|registration| hit.contains(&registration.id))
            .filter_map(|registration| registration.group_id)
            .collect::<Vec<_>>();
        let mut delivery = TapRegionDelivery::default();
        // Flutter reports outside before inside in each phase, including
        // when a point's hit counts as inside for an entire group.
        for registration in registrations.iter().filter(|registration| {
            registration.report_outside && !is_inside_tap_region(registration, hit, &hit_groups)
        }) {
            let callback = if down {
                &registration.callbacks.on_tap_outside
            } else {
                &registration.callbacks.on_tap_up_outside
            };
            if let Some(callback) = callback {
                callback(event);
                delivery.notified = true;
            }
            if down
                && can_consume
                && delivery.consumed_by.is_none()
                && registration.consume_outside_taps
            {
                delivery.consumed_by = Some(registration.id);
            }
        }
        for registration in registrations
            .iter()
            .filter(|registration| is_inside_tap_region(registration, hit, &hit_groups))
        {
            let callback = if down {
                &registration.callbacks.on_tap_inside
            } else {
                &registration.callbacks.on_tap_up_inside
            };
            if let Some(callback) = callback {
                callback(event);
                delivery.notified = true;
            }
        }
        delivery
    }

    fn raw_gesture_elements(&self, hit: &[ElementId]) -> Vec<ElementId> {
        let mut out = Vec::with_capacity(hit.len());
        for &id in hit {
            if !out.contains(&id)
                && self
                    .active_gesture_factories(id)
                    .is_some_and(|factories| !factories.is_empty())
            {
                out.push(id);
            }
        }
        out
    }

    fn dispatch_raw_gesture_stream(
        &mut self,
        key: GestureArenaKey,
        event: RawPointerEvent,
        hit: &[ElementId],
    ) -> Option<ElementId> {
        if event.phase == PointerPhase::Down && !self.input.raw_gesture_streams.contains_key(&key) {
            self.cancel_raw_gesture_stream(key, true);
            let elements = self.raw_gesture_elements(hit);
            let element = elements.first().copied()?;
            let mut active = ActiveRawGesture {
                element,
                members: Vec::new(),
                eager_down: None,
            };
            let mut rejected = Vec::new();
            for element in elements {
                let factories = self
                    .input
                    .layout_gesture_factories
                    .get(&element)
                    .map(Vec::as_slice)
                    .or_else(|| {
                        self.elements
                            .get(element.0)
                            .and_then(|entry| match entry.widget.kind() {
                                WidgetKind::RawInput { kind, .. } => kind.factory_map(),
                                _ => None,
                            })
                    })
                    .unwrap_or(&[]);
                let mapping = self
                    .input
                    .raw_recognizers
                    .get(&element)
                    .filter(|recognizers| {
                        recognizers
                            .values()
                            .any(|recognizer| recognizer.uses_raw_hit_transform())
                    })
                    .and_then(|_| self.listener_hit_transform(element));
                for factory in factories {
                    let type_id = factory.type_id();
                    let Some(recognizer) = self
                        .input
                        .raw_recognizers
                        .get_mut(&element)
                        .and_then(|recognizers| recognizers.get_mut(&type_id))
                    else {
                        continue;
                    };
                    let member = self.input.gesture_arena.add(key, false);
                    if recognizer.uses_raw_hit_transform() {
                        recognizer.set_raw_hit_transform(event.pointer, mapping.clone());
                    }
                    let decision = recognizer.observe_raw(event);
                    active.members.push(ActiveRawGestureMember {
                        element,
                        member,
                        type_id,
                        cancelled: false,
                    });
                    match decision {
                        GestureDecision::Accept(action) if active.eager_down.is_none() => {
                            active.eager_down = Some(Box::new((member, action)));
                        }
                        GestureDecision::Reject | GestureDecision::Cancelled => {
                            rejected.push(member);
                        }
                        _ => {}
                    }
                }
            }
            if active.members.is_empty() {
                let _ = self.input.gesture_arena.cancel(key);
                return None;
            }
            self.input.raw_gesture_streams.insert(key, active);
            self.input.pointer_captures.insert(key, element);
            for member in rejected {
                self.input.gesture_arena.reject(key, member);
            }
            return Some(element);
        }

        let active_members = self.input.raw_gesture_streams.get(&key).map(|active| {
            active
                .members
                .iter()
                .map(|member| (member.element, member.member, member.type_id))
                .collect::<Vec<_>>()
        })?;
        let mut release_winners = Vec::new();
        for (element, member, type_id) in active_members {
            let Some(disposition) = self.input.gesture_arena.disposition(key, member) else {
                continue;
            };
            if matches!(
                disposition,
                GestureDisposition::Rejected | GestureDisposition::Cancelled
            ) {
                continue;
            }
            let recognizer = self
                .input
                .raw_recognizers
                .get_mut(&element)
                .and_then(|recognizers| recognizers.get_mut(&type_id));
            if disposition == GestureDisposition::Accepted {
                // A winner keeps receiving its pointer's events.
                if let Some(recognizer) = recognizer {
                    match recognizer.observe_raw(event) {
                        GestureDecision::Accept(action) => recognizer.dispatch(action),
                        GestureDecision::Cancelled => recognizer.cancel_pointer(event.pointer),
                        GestureDecision::Pending | GestureDecision::Reject => {}
                    }
                }
                continue;
            }
            let decision = recognizer.map_or(GestureDecision::Reject, |recognizer| {
                recognizer.observe_raw(event)
            });
            // A resolution in a closed Flutter arena takes effect during
            // routing, before the next contender sees this same movement.
            // Otherwise a losing drag can consume its pending cancel while
            // attempting acceptance, then never report it to the app.
            match decision {
                GestureDecision::Accept(action) if event.phase == PointerPhase::Up => {
                    // A tap's release decision represents an arena sweep.
                    // Allow other candidates to process the release and
                    // withdraw before awarding the first remaining member.
                    release_winners.push((member, action));
                }
                GestureDecision::Accept(action) => {
                    self.accept_raw_gesture_action(key, member, action);
                }
                GestureDecision::Reject | GestureDecision::Cancelled => {
                    self.input.gesture_arena.reject(key, member);
                    self.apply_arena_entries(key, self.input.gesture_arena.entries(key));
                }
                GestureDecision::Pending => {}
            }
        }
        for (member, action) in release_winners {
            self.accept_raw_gesture_action(key, member, action);
        }
        let element = self.input.raw_gesture_streams.get(&key)?.element;
        if event.phase == PointerPhase::Cancel
            || (event.phase == PointerPhase::Up && event.buttons == 0)
        {
            if event.phase == PointerPhase::Cancel {
                self.cancel_raw_gesture_stream(key, true);
            } else {
                self.remove_raw_gesture_stream(key);
            }
        }
        Some(element)
    }

    fn accept_raw_gesture_action(
        &mut self,
        key: GestureArenaKey,
        member: GestureArenaMember,
        action: GestureAction,
    ) {
        let entries = self.input.gesture_arena.accept(key, member);
        self.apply_arena_entries(key, entries);
        if self.input.gesture_arena.disposition(key, member) == Some(GestureDisposition::Accepted) {
            self.dispatch_raw_gesture_action(key, member, action);
        }
    }

    fn dispatch_raw_gesture_action(
        &mut self,
        key: GestureArenaKey,
        member: GestureArenaMember,
        action: GestureAction,
    ) {
        let Some((element, type_id)) =
            self.input.raw_gesture_streams.get(&key).and_then(|active| {
                active
                    .members
                    .iter()
                    .find(|candidate| candidate.member == member)
                    .map(|candidate| (candidate.element, candidate.type_id))
            })
        else {
            return;
        };
        if let Some(recognizer) = self
            .input
            .raw_recognizers
            .get_mut(&element)
            .and_then(|recognizers| recognizers.get_mut(&type_id))
        {
            recognizer.dispatch(action);
        }
    }

    pub(super) fn apply_raw_arena_entries(
        &mut self,
        key: GestureArenaKey,
        entries: &[GestureArenaEntry],
    ) {
        let incular_gestures::GestureArenaSource::Pointer { pointer, .. } = key.source else {
            return;
        };
        let to_cancel = {
            let Some(active) = self.input.raw_gesture_streams.get_mut(&key) else {
                return;
            };
            entries
                .iter()
                .filter(|entry| {
                    matches!(
                        entry.disposition,
                        GestureDisposition::Rejected | GestureDisposition::Cancelled
                    )
                })
                .filter_map(|entry| {
                    let member = active
                        .members
                        .iter_mut()
                        .find(|member| member.member == entry.member)?;
                    if member.cancelled {
                        return None;
                    }
                    member.cancelled = true;
                    Some((member.element, member.type_id, entry.disposition))
                })
                .collect::<Vec<_>>()
        };
        for (element, type_id, disposition) in to_cancel {
            if let Some(recognizer) = self
                .input
                .raw_recognizers
                .get_mut(&element)
                .and_then(|recognizers| recognizers.get_mut(&type_id))
            {
                if disposition == GestureDisposition::Rejected {
                    recognizer.reject_pointer(pointer);
                } else {
                    recognizer.cancel_pointer(pointer);
                }
            }
        }
    }

    pub(super) fn cancel_raw_gesture_stream(&mut self, key: GestureArenaKey, notify: bool) {
        let Some(active) = self.input.raw_gesture_streams.get(&key) else {
            return;
        };
        let members = active
            .members
            .iter()
            .map(|member| {
                (
                    member.member,
                    member.element,
                    member.type_id,
                    member.cancelled,
                )
            })
            .collect::<Vec<_>>();
        let element = active.element;
        if self.input.active_gestures.contains_key(&key) {
            // Removing a raw recognizer cannot erase the scroll recognizer's
            // arena entry before it receives the terminal event.
            for &(member, _, _, _) in &members {
                self.input.gesture_arena.reject(key, member);
            }
        } else {
            let _ = self.input.gesture_arena.cancel(key);
        }
        if notify {
            for (_, member_element, type_id, cancelled) in members {
                if cancelled {
                    continue;
                }
                if let Some(recognizer) = self
                    .input
                    .raw_recognizers
                    .get_mut(&member_element)
                    .and_then(|recognizers| recognizers.get_mut(&type_id))
                {
                    if let incular_gestures::GestureArenaSource::Pointer { pointer, .. } =
                        key.source
                    {
                        recognizer.cancel_pointer(pointer);
                    } else {
                        recognizer.cancel();
                    }
                }
            }
        }
        self.input.raw_gesture_streams.remove(&key);
        if self.input.pointer_captures.get(&key) == Some(&element) {
            self.input.pointer_captures.remove(&key);
        }
    }

    fn cancel_raw_streams_for_element(&mut self, element: ElementId) {
        let streams = self
            .input
            .raw_gesture_streams
            .iter()
            .filter(|(_, active)| {
                active
                    .members
                    .iter()
                    .any(|member| member.element == element)
            })
            .map(|(key, _)| *key)
            .collect::<Vec<_>>();
        for key in streams {
            self.cancel_raw_gesture_stream(key, true);
        }
    }

    fn remove_raw_gesture_stream(&mut self, key: GestureArenaKey) {
        let Some(active) = self.input.raw_gesture_streams.remove(&key) else {
            return;
        };
        if !self.input.active_gestures.contains_key(&key) {
            let _ = self.input.gesture_arena.cancel(key);
        }
        if self.input.pointer_captures.get(&key) == Some(&active.element) {
            self.input.pointer_captures.remove(&key);
        }
    }

    pub(super) fn raw_input_unmounted(&mut self, element: ElementId) {
        self.input
            .deferred_single_taps
            .retain(|tap| tap.owner != element && tap.double_tap_owner != element);
        remove_rare(&mut self.input.tap_memories, &element);
        self.cancel_raw_streams_for_element(element);
        // An empty captured route still marks a pressed contact. A later
        // buttonless move on that stream is not an independent hover.
        for route in self.input.raw_pointer_routes.values_mut() {
            route
                .listeners
                .retain(|candidate| candidate.element != element);
            route.tap_path.retain(|candidate| *candidate != element);
        }
        let mut detached_span = false;
        self.input.mouse_hover.retain(|_, hover| {
            hover.retain(|candidate| {
                if candidate.element != element {
                    return true;
                }
                // Unlike RenderMouseRegion, a TextSpan remains valid for its
                // final exit after the paragraph is removed. Its callback
                // and transform are owned by the suspended hover route.
                detached_span |= candidate.span.is_some();
                candidate.span.is_some()
            });
            !hover.is_empty()
        });
        if detached_span {
            self.input.hover_hit_revision = self.input.hover_hit_revision.wrapping_add(1);
        }
        remove_rare(&mut self.input.layout_gesture_factories, &element);
        if let Some(mut recognizers) = remove_rare(&mut self.input.raw_recognizers, &element) {
            for recognizer in recognizers.values_mut() {
                recognizer.dispose();
            }
        }
    }
}

type ListenerCallbackSelector = fn(&ListenerCallbacks) -> &Option<Rc<dyn Fn(RawPointerEvent)>>;

struct ListenerDelivery {
    phase: Option<Rc<dyn Fn(RawPointerEvent)>>,
    routed: Option<Rc<dyn Fn(RoutedPointerEvent)>>,
}

impl ListenerDelivery {
    fn deliver(self, event: RawPointerEvent, projection: Option<PointerLocalTransform>) {
        let event = localize_with_transform(projection.as_ref(), event);
        let transform = match projection {
            Some(PointerLocalTransform::Affine(affine)) => Some(affine),
            _ => None,
        };
        if let Some(callback) = self.phase {
            callback(event);
        }
        if let Some(callback) = self.routed {
            callback(RoutedPointerEvent { event, transform });
        }
    }
}

fn localize_with_transform(
    world_to_local: Option<&PointerLocalTransform>,
    event: RawPointerEvent,
) -> RawPointerEvent {
    match world_to_local {
        Some(PointerLocalTransform::Affine(affine)) => event.transformed(Some(*affine)),
        Some(PointerLocalTransform::Projective(matrix)) => {
            event.transformed_matrix4(Some(**matrix))
        }
        None => event,
    }
}

fn is_inside_tap_region(
    registration: &TapRegistration<'_>,
    hit: &[ElementId],
    hit_groups: &[&TapRegionGroupId],
) -> bool {
    hit.contains(&registration.id)
        || registration
            .group_id
            .is_some_and(|group| hit_groups.contains(&group))
}

fn window_chrome_blocks_at(kind: &WidgetKind) -> bool {
    match kind {
        WidgetKind::Button(_)
        | WidgetKind::SelectableText { .. }
        | WidgetKind::SelectionArea { .. }
        | WidgetKind::SelectionContainer { .. }
        | WidgetKind::TextField(_)
        | WidgetKind::Gesture { .. }
        | WidgetKind::Draggable { .. } => true,
        WidgetKind::AbsorbPointer { absorbing, .. } => *absorbing,
        WidgetKind::RawInput { kind, .. } => matches!(
            **kind,
            RawInputKind::Listener { .. }
                | RawInputKind::RawGestureDetector { .. }
                | RawInputKind::TapRegion { .. }
                | RawInputKind::TextFieldTapRegion { .. }
        ),
        _ => false,
    }
}
