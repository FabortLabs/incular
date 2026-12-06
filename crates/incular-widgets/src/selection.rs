//! Retained selection registries and observable selection geometry.
//!
//! Flutter's selection containers are render-tree registrars. Incular keeps
//! the same boundary semantics, but the registrar is represented by a cheap
//! cloneable handle and the retained [`WidgetTree`](crate::internal::WidgetTree)
//! supplies the ordered selectable children. Keeping the mutable part here
//! means a selection listener can observe revisions without coupling the
//! renderer-neutral API to a particular text engine or backend.

use incular_core::{Offset, Rect, TextDirection};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::{Rc, Weak},
};

/// The current state of a selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionStatus {
    /// No selection edges are active.
    #[default]
    None,
    /// Both selection edges are at the same content position.
    Collapsed,
    /// The selection covers a non-empty range.
    Uncollapsed,
}

/// The boundary that a registered paragraph's selection edge moves to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextGranularity {
    Character,
    Word,
    Paragraph,
    Line,
    Document,
}

/// A directional movement of the start or end edge of a selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionExtendDirection {
    PreviousLine,
    NextLine,
    Forward,
    Backward,
}

impl SelectionExtendDirection {
    pub(crate) const fn forward(self) -> bool {
        matches!(self, Self::Forward | Self::NextLine)
    }

    pub(crate) const fn vertical(self) -> bool {
        matches!(self, Self::PreviousLine | Self::NextLine)
    }
}

/// Commands supported by the retained paragraph selection path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SelectionEvent {
    Clear,
    SelectAll,
    SelectWord {
        position: Offset,
    },
    /// Moves one selection edge to the character caret nearest a point in
    /// view coordinates. The other edge of an existing range stays fixed.
    CharacterEdgeUpdate {
        position: Offset,
        is_end: bool,
    },
    /// Moves one edge by whole words. If the selection began with a word
    /// command in this fragment, crossing it keeps that word selected.
    WordEdgeUpdate {
        position: Offset,
        is_end: bool,
    },
    /// Selects the logical paragraph under a point in view coordinates.
    /// With `absorb`, selects the entire addressed fragment and returns
    /// `SelectionResult::Next`, irrespective of the point.
    SelectParagraph {
        position: Offset,
        absorb: bool,
    },
    GranularlyExtend {
        forward: bool,
        is_end: bool,
        granularity: TextGranularity,
    },
    DirectionallyExtend {
        /// The horizontal baseline in view coordinates.
        dx: f32,
        is_end: bool,
        direction: SelectionExtendDirection,
    },
}

/// A content-relative selection range in UTF-16 code units, as in Flutter.
/// Endpoints preserve the anchor and extent, so a backward selection has a
/// larger start offset. These offsets are not Rust string byte indices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectedContentRange {
    pub start_offset: usize,
    pub end_offset: usize,
}

impl SelectedContentRange {
    #[must_use]
    pub const fn new(start_offset: usize, end_offset: usize) -> Self {
        Self {
            start_offset,
            end_offset,
        }
    }

    #[must_use]
    pub const fn is_collapsed(self) -> bool {
        self.start_offset == self.end_offset
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.is_collapsed()
    }
}

/// Plain-text selected content exposed to clipboard and platform adapters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectedContent {
    pub plain_text: String,
}

impl SelectedContent {
    #[must_use]
    pub fn new(plain_text: impl Into<String>) -> Self {
        Self {
            plain_text: plain_text.into(),
        }
    }
}

/// The handle orientation associated with a selection edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionHandleType {
    Left,
    Right,
    Collapsed,
}

/// Geometry for one selection boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionPoint {
    pub local_position: Offset,
    pub line_height: f32,
    pub handle_type: SelectionHandleType,
}

/// A laid-out editable's local selection edge. A caret or a selection
/// without visible glyph boxes has no directional edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSelectionPoint {
    pub point: Offset,
    pub direction: Option<TextDirection>,
}

impl TextSelectionPoint {
    #[must_use]
    pub const fn new(point: Offset, direction: Option<TextDirection>) -> Self {
        Self { point, direction }
    }
}

impl std::hash::Hash for TextSelectionPoint {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        for coordinate in [self.point.x, self.point.y] {
            // Positive and negative zero compare equal as coordinates.
            state.write_u32(if coordinate == 0. {
                0
            } else {
                coordinate.to_bits()
            });
        }
        std::hash::Hash::hash(&self.direction, state);
    }
}

/// Geometry of a retained selection container.
///
/// Positions and rectangles are local to the container, just as Flutter's
/// `SelectionGeometry` is local to its `SelectionHandler`. A container with
/// selectable content but no active selection reports `has_content = true` and
/// `status = SelectionStatus::None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionGeometry {
    pub start_selection_point: Option<SelectionPoint>,
    pub end_selection_point: Option<SelectionPoint>,
    pub selection_rects: Vec<Rect>,
    pub status: SelectionStatus,
    pub has_content: bool,
}

impl SelectionGeometry {
    #[must_use]
    pub const fn has_selection(&self) -> bool {
        !matches!(self.status, SelectionStatus::None)
    }
}

/// The read-only details delivered by [`SelectionListenerNotifier`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionDetails {
    pub range: Option<SelectedContentRange>,
    pub status: SelectionStatus,
    pub geometry: SelectionGeometry,
}

impl SelectionDetails {
    #[must_use]
    pub const fn has_selection(&self) -> bool {
        !matches!(self.status, SelectionStatus::None)
    }
}

/// Controls which selectable children a container admits.
///
/// Incular currently has one renderer-independent selectable primitive,
/// `SelectableText`. `All` admits every selectable primitive registered by the
/// retained tree; `None` is the disabled-container policy. Keeping this as an
/// explicit policy (instead of a boolean on the widget) leaves the registry
/// boundary available for future selectable primitives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectableChildPolicy {
    #[default]
    All,
    None,
}

impl SelectableChildPolicy {
    #[must_use]
    pub const fn accepts_children(self) -> bool {
        matches!(self, Self::All)
    }
}

/// Whether the owning region is still updating its selection in a gesture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectableRegionSelectionStatus {
    Changing,
    #[default]
    Finalized,
}

/// Read-only listenable for the nearest selection region's gesture status.
#[derive(Clone, Default)]
pub struct SelectableRegionSelectionStatusNotifier {
    value: Rc<std::cell::Cell<SelectableRegionSelectionStatus>>,
    change: incular_core::ChangeNotifier,
}

impl PartialEq for SelectableRegionSelectionStatusNotifier {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.value, &other.value)
    }
}

impl SelectableRegionSelectionStatusNotifier {
    #[must_use]
    pub fn value(&self) -> SelectableRegionSelectionStatus {
        self.change.track();
        self.value.get()
    }

    /// As in Flutter, another update during the same drag notifies again.
    pub fn add_listener(
        &self,
        listener: impl Fn() + 'static,
    ) -> incular_core::ChangeNotifierSubscription {
        self.change.add_listener(listener)
    }

    #[doc(hidden)]
    pub fn mark_changing(&self) {
        self.value.set(SelectableRegionSelectionStatus::Changing);
        self.change.notify_listeners();
    }

    #[doc(hidden)]
    pub fn finalize(&self) {
        if self
            .value
            .replace(SelectableRegionSelectionStatus::Finalized)
            == SelectableRegionSelectionStatus::Changing
        {
            self.change.notify_listeners();
        }
    }
}

impl crate::Listenable for SelectableRegionSelectionStatusNotifier {
    fn track(&self) {
        let _ = self.value();
    }
}

/// Inherited access to a selection region's status, without conflating
/// gesture timing with the collapsed/uncollapsed geometry of its range.
pub struct SelectableRegionSelectionStatusScope;

impl SelectableRegionSelectionStatusScope {
    #[must_use]
    pub fn maybe_of(
        context: &crate::BuildContext<'_>,
    ) -> Option<SelectableRegionSelectionStatusNotifier> {
        context.depend_on()
    }
}

/// A selection-geometry listener.
type GeometryListener = Rc<dyn Fn(SelectionGeometry) + 'static>;

#[derive(Default)]
struct SelectionAreaState {
    status_notifier: SelectableRegionSelectionStatusNotifier,
    selected_text: String,
    range: Option<SelectedContentRange>,
    geometry: SelectionGeometry,
    revision: u64,
    registered_child_count: usize,
    disabled: bool,
    next_listener: u64,
    listeners: BTreeMap<u64, Rc<dyn Fn() + 'static>>,
    /// Snapshot of `listeners` in registration order, rebuilt on add/remove.
    listener_snapshot: Rc<[Rc<dyn Fn() + 'static>]>,
    next_geometry_listener: u64,
    geometry_listeners: BTreeMap<u64, GeometryListener>,
    geometry_listener_snapshot: Rc<[GeometryListener]>,
    /// `SelectionArea.onSelectionChanged`: a collapsed range has empty
    /// content; a cleared selection has no content.
    selection_changed: Option<Rc<dyn Fn(Option<SelectedContent>) + 'static>>,
}

impl SelectionAreaState {
    fn refresh_listeners(&mut self) {
        self.listener_snapshot = self.listeners.values().cloned().collect();
    }

    fn refresh_geometry_listeners(&mut self) {
        self.geometry_listener_snapshot = self.geometry_listeners.values().cloned().collect();
    }
}

/// Observable state shared by a retained selection boundary and its clients.
#[derive(Clone, Default)]
pub struct SelectionAreaController {
    state: Rc<RefCell<SelectionAreaState>>,
}

impl std::fmt::Debug for SelectionAreaController {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SelectionAreaController")
            .field("selected_text", &self.selected_text())
            .field("status", &self.selection_geometry().status)
            .field("revision", &self.revision())
            .field("registered_child_count", &self.registered_child_count())
            .finish()
    }
}

impl PartialEq for SelectionAreaController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }
}

impl SelectionAreaController {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn selection_status_notifier(&self) -> SelectableRegionSelectionStatusNotifier {
        self.state.borrow().status_notifier.clone()
    }

    /// Text currently selected in this area, suitable for a platform clipboard.
    #[must_use]
    pub fn selected_text(&self) -> String {
        self.state.borrow().selected_text.clone()
    }

    #[must_use]
    pub fn selected_content(&self) -> Option<SelectedContent> {
        let text = self.selected_text();
        (!text.is_empty()).then(|| SelectedContent::new(text))
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.state.borrow().selected_text.is_empty()
    }

    /// The range and status currently reported by this container.
    #[must_use]
    pub fn selection(&self) -> SelectionDetails {
        let state = self.state.borrow();
        SelectionDetails {
            range: state.range,
            status: state.geometry.status,
            geometry: state.geometry.clone(),
        }
    }

    #[must_use]
    pub fn selection_geometry(&self) -> SelectionGeometry {
        self.state.borrow().geometry.clone()
    }

    /// Monotonically changes whenever selection text or geometry changes.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.state.borrow().revision
    }

    /// Number of selectable children currently registered with this boundary.
    #[must_use]
    pub fn registered_child_count(&self) -> usize {
        self.state.borrow().registered_child_count
    }

    /// Observes every selection or geometry revision. The returned token is
    /// stable for this controller and can be passed to `remove_listener`.
    pub fn add_listener(&self, listener: impl Fn() + 'static) -> u64 {
        let mut state = self.state.borrow_mut();
        let token = state.next_listener;
        state.next_listener = state
            .next_listener
            .checked_add(1)
            .expect("selection listener identity space exhausted");
        state.listeners.insert(token, Rc::new(listener));
        state.refresh_listeners();
        token
    }

    pub fn remove_listener(&self, token: u64) -> bool {
        let mut state = self.state.borrow_mut();
        let removed = state.listeners.remove(&token).is_some();
        if removed {
            state.refresh_listeners();
        }
        removed
    }

    /// Observes geometry changes with a clone of the new local geometry.
    pub fn add_geometry_listener(&self, listener: impl Fn(SelectionGeometry) + 'static) -> u64 {
        let mut state = self.state.borrow_mut();
        let token = state.next_geometry_listener;
        state.next_geometry_listener = state
            .next_geometry_listener
            .checked_add(1)
            .expect("selection geometry listener identity space exhausted");
        state.geometry_listeners.insert(token, Rc::new(listener));
        state.refresh_geometry_listeners();
        token
    }

    pub fn remove_geometry_listener(&self, token: u64) -> bool {
        let mut state = self.state.borrow_mut();
        let removed = state.geometry_listeners.remove(&token).is_some();
        if removed {
            state.refresh_geometry_listeners();
        }
        removed
    }

    /// Sets the content callback of `SelectionArea.onSelectionChanged`. It runs
    /// only when the optional selected text changes. A collapsed selection
    /// reports empty text; a cleared selection reports `None`. Setting it
    /// again replaces the previous callback.
    pub fn set_selection_changed_listener(
        &self,
        listener: impl Fn(Option<SelectedContent>) + 'static,
    ) {
        self.state.borrow_mut().selection_changed = Some(Rc::new(listener));
    }

    /// Removes the callback set by [`Self::set_selection_changed_listener`].
    pub fn clear_selection_changed_listener(&self) {
        self.state.borrow_mut().selection_changed = None;
    }

    /// Clears this controller's snapshot while retaining whether selectable
    /// content exists in the boundary. To clear a mounted region's live
    /// selection and paragraph highlights, use the runtime's
    /// `clear_selectable_region_selection` operation.
    ///
    /// A disabled boundary always reports content, matching Flutter's
    /// `_disabledGeometry`.
    pub fn clear_selection(&self) {
        let disabled = self.state.borrow().disabled;
        let has_content = disabled || self.registered_child_count() > 0;
        self.set_selection_snapshot(
            String::new(),
            None,
            SelectionGeometry {
                status: SelectionStatus::None,
                has_content,
                ..SelectionGeometry::default()
            },
        );
    }

    pub(crate) fn set_registered_child_count(&self, count: usize) {
        self.state.borrow_mut().registered_child_count = count;
    }

    pub(crate) fn set_disabled(&self, disabled: bool) {
        self.state.borrow_mut().disabled = disabled;
    }

    /// Updates the complete retained snapshot and notifies observers only
    /// when a meaningful property changed. Callbacks run after the internal
    /// borrow is released so an observer may safely query or mutate the
    /// controller.
    pub(crate) fn set_selection_snapshot(
        &self,
        selected_text: String,
        range: Option<SelectedContentRange>,
        geometry: SelectionGeometry,
    ) {
        let (listeners, geometry_listeners, geometry, content_callback) = {
            let mut state = self.state.borrow_mut();
            if state.selected_text == selected_text
                && state.range == range
                && state.geometry == geometry
            {
                return;
            }
            let had_selection = state.geometry.status != SelectionStatus::None;
            let has_selection = geometry.status != SelectionStatus::None;
            let content = state.selection_changed.as_ref().and_then(|callback| {
                let before = had_selection.then_some(state.selected_text.as_str());
                let after = has_selection.then_some(selected_text.as_str());
                (before != after).then(|| (Rc::clone(callback), after.map(SelectedContent::new)))
            });
            state.selected_text = selected_text;
            state.range = range;
            state.geometry = geometry;
            state.revision = state.revision.checked_add(1).expect("revision exhausted");
            // Only copy the geometry when a geometry observer will read it.
            let geometry = (!state.geometry_listeners.is_empty()).then(|| state.geometry.clone());
            (
                Rc::clone(&state.listener_snapshot),
                Rc::clone(&state.geometry_listener_snapshot),
                geometry,
                content,
            )
        };
        if let Some((callback, content)) = content_callback {
            callback(content);
        }
        for listener in listeners.iter() {
            listener();
        }
        if let Some(geometry) = geometry {
            for listener in geometry_listeners.iter() {
                listener(geometry.clone());
            }
        }
    }
}

pub(crate) type SelectedContentCombiner = dyn Fn(&[&str]) -> String;

/// The concrete retained delegate used by the higher-level selection container widget.
#[derive(Clone)]
pub struct SelectionContainerDelegate {
    controller: SelectionAreaController,
    policy: SelectableChildPolicy,
    combine_selected_content: Option<Rc<SelectedContentCombiner>>,
}

impl std::fmt::Debug for SelectionContainerDelegate {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SelectionContainerDelegate")
            .field("controller", &self.controller)
            .field("policy", &self.policy)
            .field(
                "custom_selected_content",
                &self.combine_selected_content.is_some(),
            )
            .finish()
    }
}

impl PartialEq for SelectionContainerDelegate {
    fn eq(&self, other: &Self) -> bool {
        self.policy == other.policy
            && self.controller == other.controller
            && crate::util::same_rc(
                &self.combine_selected_content,
                &other.combine_selected_content,
            )
    }
}

impl Default for SelectionContainerDelegate {
    fn default() -> Self {
        Self::new()
    }
}

impl SelectionContainerDelegate {
    #[must_use]
    pub fn new() -> Self {
        Self {
            controller: SelectionAreaController::new(),
            policy: SelectableChildPolicy::All,
            combine_selected_content: None,
        }
    }

    #[must_use]
    pub fn with_controller(controller: SelectionAreaController) -> Self {
        Self {
            controller,
            policy: SelectableChildPolicy::All,
            combine_selected_content: None,
        }
    }

    #[must_use]
    pub fn disabled() -> Self {
        let controller = SelectionAreaController::new();
        controller.set_disabled(true);
        controller.clear_selection();
        Self {
            controller,
            policy: SelectableChildPolicy::None,
            combine_selected_content: None,
        }
    }

    #[must_use]
    pub fn controller(&self) -> SelectionAreaController {
        self.controller.clone()
    }

    #[must_use]
    pub const fn policy(&self) -> SelectableChildPolicy {
        self.policy
    }

    #[must_use]
    pub fn selectable_child_policy(mut self, policy: SelectableChildPolicy) -> Self {
        self.policy = policy;
        self.controller.set_disabled(!policy.accepts_children());
        if !policy.accepts_children() {
            self.controller.clear_selection();
        }
        self
    }

    /// Produces the plain text exposed to the enclosing selection region and
    /// clipboard. Each fragment is the selected part of one child, in
    /// document order. This changes content only, not hit or selection ranges.
    #[must_use]
    pub fn combine_selected_content_with(
        mut self,
        combine: impl Fn(&[&str]) -> String + 'static,
    ) -> Self {
        self.combine_selected_content = Some(Rc::new(combine));
        self
    }

    pub(crate) fn content_combiner(&self) -> Option<&SelectedContentCombiner> {
        self.combine_selected_content.as_deref()
    }

    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.policy.accepts_children()
    }
}

#[derive(Default)]
struct SelectionNotifierState {
    registered: bool,
    initial_notification_skipped: bool,
    controller_listener: Option<u64>,
    next_listener: u64,
    listeners: BTreeMap<u64, Rc<dyn Fn() + 'static>>,
    listener_snapshot: Rc<[Rc<dyn Fn() + 'static>]>,
}

impl SelectionNotifierState {
    fn refresh_listeners(&mut self) {
        self.listener_snapshot = self.listeners.values().cloned().collect();
    }
}

/// ChangeNotifier-like bridge for selection details.
#[derive(Clone)]
pub struct SelectionListenerNotifier {
    controller: SelectionAreaController,
    state: Rc<RefCell<SelectionNotifierState>>,
}

impl std::fmt::Debug for SelectionListenerNotifier {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SelectionListenerNotifier")
            .field("registered", &self.registered())
            .field("revision", &self.controller.revision())
            .finish()
    }
}

impl PartialEq for SelectionListenerNotifier {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }
}

impl Default for SelectionListenerNotifier {
    fn default() -> Self {
        Self::new()
    }
}

impl SelectionListenerNotifier {
    #[must_use]
    pub fn new() -> Self {
        Self {
            controller: SelectionAreaController::new(),
            state: Rc::new(RefCell::new(SelectionNotifierState::default())),
        }
    }

    /// Returns the details, or panics with the same misuse contract as
    /// Flutter's getter when no `SelectionListener` owns this notifier.
    #[must_use]
    pub fn selection(&self) -> SelectionDetails {
        self.try_selection()
            .unwrap_or_else(|| panic!("Selection client has not been registered to this notifier."))
    }

    #[must_use]
    pub fn try_selection(&self) -> Option<SelectionDetails> {
        self.registered().then(|| self.controller.selection())
    }

    #[must_use]
    pub fn registered(&self) -> bool {
        self.state.borrow().registered
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.controller.revision()
    }

    pub fn add_listener(&self, listener: impl Fn() + 'static) -> u64 {
        let mut state = self.state.borrow_mut();
        let token = state.next_listener;
        state.next_listener = state
            .next_listener
            .checked_add(1)
            .expect("selection notifier listener identity space exhausted");
        state.listeners.insert(token, Rc::new(listener));
        state.refresh_listeners();
        token
    }

    pub fn remove_listener(&self, token: u64) -> bool {
        let mut state = self.state.borrow_mut();
        let removed = state.listeners.remove(&token).is_some();
        if removed {
            state.refresh_listeners();
        }
        removed
    }

    /// Registers the notifier with its retained selection delegate. The
    /// widget tree invokes this during mount and unregisters during unmount;
    /// it is public as a useful lifecycle hook for custom retained hosts.
    pub fn register(&self) -> bool {
        {
            let mut state = self.state.borrow_mut();
            if state.registered {
                return false;
            }
            state.registered = true;
            state.initial_notification_skipped = false;
        }
        let weak: Weak<RefCell<SelectionNotifierState>> = Rc::downgrade(&self.state);
        let controller = self.controller.clone();
        let token = self.controller.add_listener(move || {
            let Some(state) = weak.upgrade() else {
                return;
            };
            let should_notify = {
                let mut state = state.borrow_mut();
                if state.initial_notification_skipped {
                    true
                } else {
                    state.initial_notification_skipped = true;
                    controller.selection().has_selection()
                }
            };
            if !should_notify {
                return;
            }
            let listeners = Rc::clone(&state.borrow().listener_snapshot);
            for listener in listeners.iter() {
                listener();
            }
        });
        self.state.borrow_mut().controller_listener = Some(token);
        true
    }

    pub fn unregister(&self) -> bool {
        let token = {
            let mut state = self.state.borrow_mut();
            if !state.registered {
                return false;
            }
            state.registered = false;
            state.initial_notification_skipped = false;
            state.controller_listener.take()
        };
        if let Some(token) = token {
            self.controller.remove_listener(token);
        }
        true
    }

    /// Releases the registration and all observer callbacks.
    pub fn dispose(&self) {
        self.unregister();
        let mut state = self.state.borrow_mut();
        state.listeners.clear();
        state.refresh_listeners();
    }

    pub(crate) fn controller(&self) -> SelectionAreaController {
        self.controller.clone()
    }
}
