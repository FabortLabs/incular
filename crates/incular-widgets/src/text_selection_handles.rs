//! Flutter's text selection handles for editable text: the teardrop
//! endpoints that a touch selection shows at the ends of the caret or the
//! selection (`widgets/text_selection.dart` `TextSelectionHandleType` and
//! `material/text_selection.dart` `getHandleAnchor`).
//!
//! The widgets layer decides *when* handles show and *where* their endpoints
//! sit. How a handle looks is the builder's job: Material paints a teardrop,
//! and a bare [`EditableText`] (like Flutter's) installs none.
//!
//! [`EditableText`]: crate::EditableText

use crate::{
    BuildContext, Opacity, OpacityController, OverlayPortal, Positioned, SelectionHandleType,
    SizedBox, Stack, StackFit, TransientRole, Widget, tree::RetainedState,
};
use incular_config::{Clip, TextDirection};
use incular_core::{Offset, Rect, Size, time::Instant};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

/// Flutter `material/text_selection.dart` `_kHandleSize`: the side of the
/// square every handle is laid out in.
pub const SELECTION_HANDLE_SIZE: f32 = 22.0;

/// Layout of a selection handle relative to the caret endpoint it marks.
/// The anchor is measured from the handle's top-left; it may be outside the
/// visible box when the visual handle sits clear of the text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSelectionHandleLayout {
    pub size: Size,
    pub anchor: Offset,
}

impl TextSelectionHandleLayout {
    #[must_use]
    pub const fn new(size: Size, anchor: Offset) -> Self {
        Self { size, anchor }
    }

    pub(crate) fn standard(handle_type: SelectionHandleType) -> Self {
        let anchor = match handle_type {
            SelectionHandleType::Collapsed => Offset::new(SELECTION_HANDLE_SIZE / 2., -4.),
            SelectionHandleType::Left => Offset::new(SELECTION_HANDLE_SIZE, 0.),
            SelectionHandleType::Right => Offset::ZERO,
        };
        Self::new(
            Size::new(SELECTION_HANDLE_SIZE, SELECTION_HANDLE_SIZE),
            anchor,
        )
    }

    #[must_use]
    pub fn rect(self, endpoint: Offset) -> Rect {
        Rect::from_origin_size(endpoint - self.anchor, self.size)
    }

    /// Enlarges the visual handle around its center to the minimum
    /// interactive dimensions, without moving its tip.
    #[must_use]
    pub fn interactive_rect(self, endpoint: Offset) -> Rect {
        let rect = self.rect(endpoint);
        let width = self.size.width.max(MIN_INTERACTIVE_DIMENSION);
        let height = self.size.height.max(MIN_INTERACTIVE_DIMENSION);
        Rect::from_origin_size(
            rect.origin
                - Offset::new(
                    (width - rect.size.width) * 0.5,
                    (height - rect.size.height) * 0.5,
                ),
            Size::new(width, height),
        )
    }

    fn clearance_below_endpoint(self) -> f32 {
        self.size.height * 0.5 - self.anchor.y
            + self.size.height.max(MIN_INTERACTIVE_DIMENSION) * 0.5
    }
}

/// One handle of a text field's selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSelectionHandle {
    /// The artwork to draw, independent of the boundary a drag moves.
    pub handle_type: SelectionHandleType,
    /// The endpoint the handle's tip touches: the bottom of the endpoint's
    /// caret line, in the field's global coordinates.
    pub anchor: Offset,
    /// Height of the caret line the endpoint sits on.
    pub line_height: f32,
    /// Direction of the text at the endpoint.
    pub direction: TextDirection,
}

impl TextSelectionHandle {
    /// The handle's box in global coordinates. Offsets follow Flutter's
    /// `MaterialTextSelectionHandleControls.getHandleAnchor`, which places
    /// the tip of each teardrop on [`anchor`](Self::anchor).
    #[must_use]
    pub fn rect(&self) -> Rect {
        TextSelectionHandleLayout::standard(self.handle_type).rect(self.anchor)
    }

    /// The area a touch on the handle is recognised in: Flutter
    /// `_SelectionHandleOverlay.build`, which expands the handle's rect to
    /// include a circle of `kMinInteractiveDimension` diameter around its
    /// centre. The result is a square of that side, centred on the handle.
    #[must_use]
    pub fn interactive_rect(&self) -> Rect {
        TextSelectionHandleLayout::standard(self.handle_type).interactive_rect(self.anchor)
    }
}

/// Flutter `kMinInteractiveDimension`: the smallest touch target a handle
/// gets, in logical pixels.
pub const MIN_INTERACTIVE_DIMENSION: f32 = 48.0;

/// The handles of a text field's selection: a collapsed caret handle, or a
/// start and an end handle for a range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSelectionHandles {
    /// The collapsed handle, or the range's start handle.
    pub start: TextSelectionHandle,
    /// The range's end handle; `None` when the selection is collapsed.
    pub end: Option<TextSelectionHandle>,
}

/// The painted handle positions and independent endpoint visibility in an
/// editor's own viewport. Positions stay on the viewport edge when a
/// selection is scrolled out of view; the handle can then fade in place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSelectionHandleViewport {
    pub handles: TextSelectionHandles,
    pub start_in_viewport: bool,
    pub end_in_viewport: bool,
}

/// The logical part of the selection targeted by a handle. Its artwork
/// can point left or right independently of which boundary the drag moves.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSelectionHandleEndpoint {
    Collapsed,
    Start,
    End,
}

impl TextSelectionHandles {
    #[doc(hidden)]
    #[must_use]
    pub fn endpoint(&self, endpoint: TextSelectionHandleEndpoint) -> Option<TextSelectionHandle> {
        match endpoint {
            TextSelectionHandleEndpoint::Collapsed | TextSelectionHandleEndpoint::Start => {
                Some(self.start)
            }
            TextSelectionHandleEndpoint::End => self.end,
        }
    }

    /// The handle under `point` in global coordinates, or `None`. A point
    /// counts when it lies in the handle's [`interactive_rect`]; when both
    /// handles' areas cover it, the handle whose tip is nearer wins.
    ///
    /// [`interactive_rect`]: TextSelectionHandle::interactive_rect
    #[must_use]
    pub fn hit_test(&self, point: Offset) -> Option<SelectionHandleType> {
        self.hit_test_endpoint(point)
            .and_then(|endpoint| self.endpoint(endpoint))
            .map(|handle| handle.handle_type)
    }

    fn hit_test_endpoint(&self, point: Offset) -> Option<TextSelectionHandleEndpoint> {
        use TextSelectionHandleEndpoint::{Collapsed, End, Start};
        let start_endpoint =
            if self.end.is_none() && self.start.handle_type == SelectionHandleType::Collapsed {
                Collapsed
            } else {
                Start
            };
        let start = self
            .start
            .interactive_rect()
            .contains(point)
            .then_some(self.start);
        let end = self
            .end
            .filter(|end| end.interactive_rect().contains(point));
        match (start, end) {
            (Some(start), Some(end)) => {
                let distance = |handle: &TextSelectionHandle| {
                    let delta = point - handle.anchor;
                    delta.x * delta.x + delta.y * delta.y
                };
                if distance(&end) < distance(&start) {
                    Some(End)
                } else {
                    Some(start_endpoint)
                }
            }
            (Some(_), None) => Some(start_endpoint),
            (None, end) => end.map(|_| End),
        }
    }
}

/// Builds the handles overlay. The returned widget fills the overlay and
/// places each handle from [`TextSelectionHandles`], in global coordinates.
pub type TextSelectionHandlesBuilder =
    Rc<dyn for<'a> Fn(&BuildContext<'a>, &TextSelectionHandles) -> Widget>;

/// Builds the positioned artwork for one handle in the overlay. The editor
/// automatically fades this widget as its endpoint enters or leaves view.
pub type TextSelectionHandleBuilder =
    Rc<dyn for<'a> Fn(&BuildContext<'a>, &TextSelectionHandle) -> Widget>;

#[derive(Clone)]
pub(crate) enum HandleOverlayBuilder {
    Together(TextSelectionHandlesBuilder),
    Individual(TextSelectionHandleBuilder),
}

#[derive(Default)]
struct HandleFade {
    controller: OpacityController,
    visible: Cell<bool>,
}

impl HandleFade {
    fn new_hidden() -> Self {
        let fade = Self::default();
        fade.controller.set_opacity(0.);
        fade
    }

    fn reset(&self) {
        self.controller.animation().stop();
        self.controller.set_opacity(0.);
        self.visible.set(false);
    }

    fn update(&self, visible: bool, now: Instant) -> bool {
        if self.visible.replace(visible) != visible {
            let target = if visible { 1. } else { 0. };
            let remaining = (target - self.controller.opacity()).abs();
            if remaining > 0. {
                self.controller.animate_to(
                    target,
                    Duration::from_millis(150).mul_f32(remaining),
                    now,
                );
            } else {
                self.controller.animation().stop();
            }
        }
        self.controller.animation().is_active()
    }
}

/// The visible handles of one editable text element. The runtime shows them
/// after a touch selection and keeps them on the selection's endpoints.
pub struct TextSelectionHandlesState {
    handles: RefCell<Option<TextSelectionHandles>>,
    collapsed_layout: Cell<TextSelectionHandleLayout>,
    revision: RefCell<Rc<Cell<u64>>>,
    magnifier: RefCell<Option<Rc<crate::magnifier::TextMagnifierState>>>,
    individual_fades: RefCell<Option<(HandleFade, HandleFade)>>,
    #[cfg(debug_assertions)]
    _allocation: Option<incular_core::memory::allocations::ObjectLifetime>,
}

impl RetainedState for TextSelectionHandlesState {
    fn rebind_revision(&self, revision: Rc<Cell<u64>>) {
        *self.revision.borrow_mut() = revision.clone();
        if let Some(magnifier) = self.magnifier.borrow().as_ref() {
            magnifier.rebind_revision(revision);
        }
    }
}

impl TextSelectionHandlesState {
    pub(crate) fn new(
        revision: Rc<Cell<u64>>,
        collapsed_layout: TextSelectionHandleLayout,
    ) -> Self {
        Self {
            handles: RefCell::new(None),
            collapsed_layout: Cell::new(collapsed_layout),
            magnifier: RefCell::new(None),
            individual_fades: RefCell::new(None),
            revision: RefCell::new(revision),
            #[cfg(debug_assertions)]
            _allocation: incular_core::memory::allocations::ObjectLifetime::new_if_observed(
                "widgets",
                "TextSelectionOverlay",
            ),
        }
    }

    fn configure_individual(&self, enabled: bool) {
        let mut fades = self.individual_fades.borrow_mut();
        match (enabled, fades.is_some()) {
            (true, false) => *fades = Some((HandleFade::new_hidden(), HandleFade::new_hidden())),
            (false, true) => *fades = None,
            _ => {}
        }
    }

    #[doc(hidden)]
    #[must_use]
    pub fn uses_individual_presentation(&self) -> bool {
        self.individual_fades.borrow().is_some()
    }

    /// Current opacities in the individually built overlay. An absent end
    /// represents a collapsed selection, not a hidden range endpoint.
    #[must_use]
    pub fn individual_handle_opacities(&self) -> Option<(f32, Option<f32>)> {
        let handles = self.handles()?;
        let fades = self.individual_fades.borrow();
        let (start, end) = fades.as_ref()?;
        Some((
            start.controller.opacity(),
            handles.end.map(|_| end.controller.opacity()),
        ))
    }

    /// Applies the render viewport's clamped positions and visibility to
    /// the independent handle layers. Returns outstanding frame demand.
    #[doc(hidden)]
    pub fn update_individual_viewport(
        &self,
        viewport: TextSelectionHandleViewport,
        now: Instant,
    ) -> bool {
        let changed = self.update(viewport.handles);
        let fades = self.individual_fades.borrow();
        let Some((start, end)) = fades.as_ref() else {
            return changed;
        };
        let start_live = start.update(viewport.start_in_viewport, now);
        let end_live = if viewport.handles.end.is_some() {
            end.update(viewport.end_in_viewport, now)
        } else {
            end.reset();
            false
        };
        changed || start_live || end_live
    }

    pub(crate) fn magnifier(&self) -> Option<Rc<crate::magnifier::TextMagnifierState>> {
        self.magnifier.borrow().clone()
    }

    pub(crate) fn configure_magnifier(&self, enabled: bool) {
        let mut magnifier = self.magnifier.borrow_mut();
        if enabled {
            magnifier.get_or_insert_with(|| {
                Rc::new(crate::magnifier::TextMagnifierState::new(
                    self.revision.borrow().clone(),
                ))
            });
        } else {
            let _ = magnifier.take();
        }
    }

    /// A range handle has standard artwork; the collapsed marker can
    /// instead have a caller-supplied knob smaller than its hit region.
    #[doc(hidden)]
    pub fn knob_contains(&self, endpoint: TextSelectionHandleEndpoint, point: Offset) -> bool {
        let Some(handle) = self
            .handles()
            .and_then(|handles| handles.endpoint(endpoint))
        else {
            return false;
        };
        if endpoint == TextSelectionHandleEndpoint::Collapsed {
            self.collapsed_layout
                .get()
                .rect(handle.anchor)
                .contains(point)
        } else {
            handle.rect().contains(point)
        }
    }

    fn bump(&self) {
        let revision = self.revision.borrow().clone();
        revision.set(revision.get().wrapping_add(1));
    }

    /// Whether handles are showing.
    #[must_use]
    pub fn is_showing(&self) -> bool {
        self.handles.borrow().is_some()
    }

    /// Shows `handles`, replacing any showing handles.
    pub fn show(&self, handles: TextSelectionHandles) {
        *self.handles.borrow_mut() = Some(handles);
        self.bump();
    }

    /// Moves the showing handles to `handles` when they differ. Does nothing
    /// while hidden. Returns whether the layout changed, so a caller only
    /// schedules a rebuild on a real change.
    pub fn update(&self, handles: TextSelectionHandles) -> bool {
        let mut current = self.handles.borrow_mut();
        match current.as_mut() {
            Some(showing) if *showing != handles => {
                *showing = handles;
                drop(current);
                self.bump();
                true
            }
            _ => false,
        }
    }

    /// Hides the handles. Returns whether they were showing.
    pub fn hide(&self) -> bool {
        let was_showing = self.handles.borrow_mut().take().is_some();
        if was_showing {
            if let Some((start, end)) = self.individual_fades.borrow().as_ref() {
                start.reset();
                end.reset();
            }
            self.bump();
        }
        was_showing
    }

    /// The showing handles.
    #[must_use]
    pub fn handles(&self) -> Option<TextSelectionHandles> {
        *self.handles.borrow()
    }

    /// The handle under `point` among the showing handles.
    #[must_use]
    pub fn hit_test(&self, point: Offset) -> Option<SelectionHandleType> {
        let endpoint = self.hit_test_endpoint(point)?;
        self.handles()?
            .endpoint(endpoint)
            .map(|handle| handle.handle_type)
    }

    #[doc(hidden)]
    #[must_use]
    pub fn hit_test_endpoint(&self, point: Offset) -> Option<TextSelectionHandleEndpoint> {
        let handles = self.handles()?;
        if handles.end.is_none() && handles.start.handle_type == SelectionHandleType::Collapsed {
            return self
                .collapsed_layout
                .get()
                .interactive_rect(handles.start.anchor)
                .contains(point)
                .then_some(TextSelectionHandleEndpoint::Collapsed);
        }
        handles.hit_test_endpoint(point)
    }

    pub(crate) fn caret_reveal_bottom_clearance(&self) -> f32 {
        self.collapsed_layout.get().clearance_below_endpoint()
    }
}

/// Lays `child` out unchanged and keeps a zero-size portal beside it that
/// presents the handles while `state` shows them. As with the context menu,
/// the child keeps its element when the handles toggle.
pub(crate) fn with_text_selection_handles(
    child: impl Fn(Rc<TextSelectionHandlesState>) -> Widget + 'static,
    builder: HandleOverlayBuilder,
    collapsed_layout: Option<TextSelectionHandleLayout>,
    magnifier: crate::TextMagnifierConfiguration,
) -> Widget {
    let collapsed_layout = collapsed_layout
        .unwrap_or_else(|| TextSelectionHandleLayout::standard(SelectionHandleType::Collapsed));
    Widget::retained_builder(
        move |revision| TextSelectionHandlesState::new(revision, collapsed_layout),
        move |state, _, _| {
            let portal = editable_handles_portal(state, &builder, collapsed_layout, &magnifier);
            Stack::new([
                child(state.clone()),
                Positioned::builder()
                    .left(0.0)
                    .top(0.0)
                    .width(0.0)
                    .height(0.0)
                    .child(portal)
                    .build()
                    .into(),
            ])
            .fit(StackFit::Passthrough)
            .clip_behavior(Clip::None)
            .into()
        },
        false,
    )
}

fn fade_handle_artwork(controller: OpacityController, mut artwork: Widget) -> Widget {
    if let crate::tree::WidgetKind::Positioned { child, .. } = artwork.kind_mut() {
        // Stack parent data belongs to the externally positioned handle.
        // Fade the artwork below it instead of inserting a render parent
        // between Positioned and Stack.
        *child = Opacity::controlled(controller, child.clone()).into();
        artwork
    } else {
        Opacity::controlled(controller, artwork).into()
    }
}

pub(crate) fn editable_handles_portal(
    state: &TextSelectionHandlesState,
    builder: &HandleOverlayBuilder,
    collapsed_layout: TextSelectionHandleLayout,
    magnifier: &crate::TextMagnifierConfiguration,
) -> OverlayPortal {
    state.collapsed_layout.set(collapsed_layout);
    state.configure_individual(matches!(builder, HandleOverlayBuilder::Individual(_)));
    state.configure_magnifier(magnifier.has_builder());
    let handles = state.handles();
    let lens = state.magnifier().and_then(|state| state.overlay(magnifier));
    let mut portal = OverlayPortal::new(SizedBox::shrink())
        .role(TransientRole::ContextMenu)
        .show(handles.is_some() || lens.is_some());
    if handles.is_some() || lens.is_some() {
        let builder = builder.clone();
        let opacities = state
            .individual_fades
            .borrow()
            .as_ref()
            .map(|(start, end)| (start.controller.clone(), end.controller.clone()));
        let handles_in_lens = magnifier.displays_handles_in_magnifier();
        // Placement may run more than once to settle overlay
        // geometry. Reuse the logical builder during those passes.
        let content = Widget::from(crate::Builder::new(move |context| {
            let handles = handles.map(|handles| {
                // A handle belongs to its editor's tap region.
                let child = match (&builder, &opacities) {
                    (HandleOverlayBuilder::Together(build), _) => build(context, &handles),
                    (HandleOverlayBuilder::Individual(build), Some((start, end))) => {
                        let mut children = Vec::with_capacity(2);
                        children.push(fade_handle_artwork(
                            start.clone(),
                            build(context, &handles.start),
                        ));
                        if let Some(handle) = handles.end {
                            children
                                .push(fade_handle_artwork(end.clone(), build(context, &handle)));
                        }
                        Stack::new(children)
                            .fit(StackFit::Passthrough)
                            .clip_behavior(Clip::None)
                            .into()
                    }
                    (HandleOverlayBuilder::Individual(_), None) => unreachable!(),
                };
                Widget::from(crate::TextFieldTapRegion::new(child))
            });
            match (handles, lens.clone()) {
                (Some(handles), Some(lens)) => {
                    // A backdrop lens samples what precedes it. Keep
                    // both overlays in one stack so opening order
                    // cannot determine whether the knobs are sampled.
                    let children = if handles_in_lens {
                        [handles, lens]
                    } else {
                        [lens, handles]
                    };
                    Stack::new(children)
                        .fit(StackFit::Passthrough)
                        .clip_behavior(Clip::None)
                        .into()
                }
                (Some(widget), None) | (None, Some(widget)) => widget,
                (None, None) => SizedBox::shrink().into(),
            }
        }));
        portal = portal.overlay_child_bounds_builder(move |_, _| content.clone());
    }
    portal
}
