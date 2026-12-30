//! Selection gestures for one application-defined selectable surface.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use incular_config::{Clip, StackFit, TargetPlatform};
use incular_core::{
    DragStartBehavior, Matrix4, Offset, Point64, PointerDeviceKind, Rect, Rect64, Size,
    TextDirection, reactivity::DependencySource,
};
use incular_gestures::{
    ArenaGestureRecognizer, GestureCallbacks, GestureRecognizerFactoryWithHandlers,
    LongPressGestureRecognizer, PanGestureRecognizer, TapAndDragCallbacks,
    TapAndDragGestureRecognizer, TapDownDetails,
};
use incular_platform::HapticFeedbackType;
use incular_rendering::LayerLink;

use crate::{
    Builder, Center, CompositedTransformFollower, CompositedTransformTarget, ContextMenuController,
    Focus, FocusNode, GestureDetector, HitTestBehavior, IgnorePointer, MagnifierInfo,
    OverlayPortal, Positioned, RawGestureDetector, SelectableRegionSelectionStatusNotifier,
    SelectedContent, SelectionAreaController, SelectionDetails, SelectionEvent, SelectionPoint,
    SelectionResult, SizedBox, Stack, TextGranularity, TextMagnifierConfiguration,
    TextSelectionHandle, TextSelectionHandleBuilder, TextSelectionHandleLayout,
    TextSelectionToolbarAnchors, TransientDismissPolicy, TransientRole, Widget,
};

type SecondaryMenuBuilder = Rc<
    dyn for<'a> Fn(
        &crate::BuildContext<'a>,
        TextSelectionToolbarAnchors,
        &SelectionAreaController,
    ) -> Widget,
>;

/// An application-defined selectable. Event positions are in view coordinates;
/// the selection details it reports are local to its mounted surface.
pub trait Selectable {
    fn dispatch_selection_event(&self, event: SelectionEvent) -> SelectionResult;
    fn selection_details(&self) -> SelectionDetails;
    fn selected_content(&self) -> Option<SelectedContent>;

    /// Observes the current composited endpoint anchors. An anchor may
    /// be linked before its artwork becomes visible. A missing link
    /// means the corresponding endpoint has no published anchor.
    fn push_handle_layers(&self, _start: Option<LayerLink>, _end: Option<LayerLink>) {}
}

/// Routes selection gestures to a single custom selectable, which owns its
/// own hit-to-content mapping and highlight. This is a leaf selection
/// boundary; ordinary paragraph selection still uses `SelectableRegion`.
///
/// The supplied controller publishes the custom selection's geometry and
/// text after dispatch. A caller may opt in to interactive selection handles
/// and a secondary-click menu. No menu artwork or actions are supplied by
/// default. Traversal across multiple selectable surfaces is not managed.
#[derive(Clone)]
pub struct SelectableSurface {
    child: Widget,
    selectable: Rc<dyn Selectable>,
    controller: SelectionAreaController,
    focus_node: FocusNode,
    platform: TargetPlatform,
    handle_builder: Option<TextSelectionHandleBuilder>,
    magnifier: TextMagnifierConfiguration,
    secondary_menu_builder: Option<SecondaryMenuBuilder>,
}

impl SelectableSurface {
    #[must_use]
    pub fn new(child: impl Into<Widget>, selectable: Rc<dyn Selectable>) -> Self {
        Self {
            child: child.into(),
            selectable,
            controller: SelectionAreaController::new(),
            focus_node: FocusNode::new(),
            platform: TargetPlatform::current(),
            handle_builder: None,
            magnifier: TextMagnifierConfiguration::disabled(),
            secondary_menu_builder: None,
        }
    }

    #[must_use]
    pub fn controller(&self) -> &SelectionAreaController {
        &self.controller
    }

    #[must_use]
    pub fn with_controller(mut self, controller: SelectionAreaController) -> Self {
        self.controller = controller;
        self
    }

    #[must_use]
    pub fn focus_node(mut self, node: FocusNode) -> Self {
        self.focus_node = node;
        self
    }

    /// Supplies the handle artwork; the surface positions it over the
    /// actual locally reported selection endpoints.
    #[must_use]
    pub fn selection_handle_builder(
        mut self,
        builder: impl for<'a> Fn(&crate::BuildContext<'a>, &TextSelectionHandle) -> Widget + 'static,
    ) -> Self {
        self.handle_builder = Some(Rc::new(builder));
        self
    }

    /// Configures the view-space lens for an active handle drag.
    /// No magnifier is built unless the caller supplies a builder.
    #[must_use]
    pub fn magnifier_configuration(mut self, configuration: TextMagnifierConfiguration) -> Self {
        self.magnifier = configuration;
        self
    }

    /// Builds application-defined menu content in the root overlay after a
    /// secondary click. The builder receives the click anchor and live
    /// selection. It supplies its own positioning, artwork and actions.
    #[must_use]
    pub fn secondary_context_menu_builder(
        mut self,
        builder: impl for<'a> Fn(
            &crate::BuildContext<'a>,
            TextSelectionToolbarAnchors,
            &SelectionAreaController,
        ) -> Widget
        + 'static,
    ) -> Self {
        self.secondary_menu_builder = Some(Rc::new(builder));
        self
    }

    #[must_use]
    pub fn platform(mut self, platform: TargetPlatform) -> Self {
        self.platform = platform;
        self
    }
}

#[derive(Default)]
struct DeferredEdge {
    generation: Cell<u64>,
    latest: Cell<Option<SelectionEvent>>,
    queued: Cell<bool>,
}

impl DeferredEdge {
    fn clear(&self) {
        if self.latest.take().is_some() || self.queued.get() {
            self.generation.set(self.generation.get().wrapping_add(1));
            self.queued.set(false);
        }
    }
}

#[derive(Default)]
struct SurfacePointer {
    edge: DeferredEdge,
    keyboard_end: Cell<Option<bool>>,
    keyboard_column: Cell<Option<f32>>,
    selectable: RefCell<Option<Weak<dyn Selectable>>>,
    status: RefCell<Option<SelectableRegionSelectionStatusNotifier>>,
}

impl SurfacePointer {
    fn bind(
        &self,
        selectable: &Rc<dyn Selectable>,
        status: SelectableRegionSelectionStatusNotifier,
    ) {
        let same_selectable = self
            .selectable
            .borrow()
            .as_ref()
            .and_then(Weak::upgrade)
            .is_some_and(|mounted| Rc::ptr_eq(&mounted, selectable));
        if !same_selectable || self.status.borrow().as_ref() != Some(&status) {
            self.detach();
            self.selectable.replace(Some(Rc::downgrade(selectable)));
            self.status.replace(Some(status));
        }
    }

    fn detach(&self) {
        self.edge.clear();
        self.keyboard_end.set(None);
        self.keyboard_column.set(None);
        let status = self.status.borrow_mut().take();
        if let Some(status) = status {
            status.finalize();
        }
    }
}

#[derive(Default)]
struct MountedSurface {
    pointer: Rc<SurfacePointer>,
    handles: RefCell<Option<Rc<SurfaceHandles>>>,
    menu: Rc<SurfaceMenu>,
}

#[derive(Default)]
struct SurfaceMenu {
    host: ContextMenuController,
    builder: RefCell<Option<SecondaryMenuBuilder>>,
    last_secondary: Cell<Option<Offset>>,
}

impl SurfaceMenu {
    fn hide(&self) {
        self.last_secondary.set(None);
        self.host.remove();
    }

    fn show(self: &Rc<Self>, position: Offset, selection: &SelectionAreaController) {
        if self.builder.borrow().is_none() {
            return;
        }
        let geometry = selection.selection_geometry();
        if !self.host.is_shown()
            && geometry.start_selection_point.is_none()
            && geometry.end_selection_point.is_none()
        {
            return;
        }
        self.last_secondary.set(Some(position));
        let state = Rc::downgrade(self);
        let selection = selection.clone();
        self.host.show(move |context| {
            let builder = state
                .upgrade()
                .and_then(|state| state.builder.borrow().clone());
            builder.map_or_else(
                || SizedBox::shrink().into(),
                |builder| {
                    builder(
                        context,
                        TextSelectionToolbarAnchors::at(position),
                        &selection,
                    )
                },
            )
        });
    }
}

#[derive(Clone, Copy)]
enum DeferredEdgeTarget {
    Pointer,
    Handle(usize),
}

#[derive(Clone, Copy)]
struct ActiveGrip {
    position: Offset,
    is_touch: bool,
}

#[derive(Default)]
struct SurfaceHandles {
    endpoints: Cell<[Option<SelectionPoint>; 2]>,
    selectable: RefCell<Option<Weak<dyn Selectable>>>,
    shown: Cell<bool>,
    active_grips: Cell<[Option<ActiveGrip>; 2]>,
    drag_edges: [DeferredEdge; 2],
    lens_gesture: Cell<Option<(usize, Offset)>>,
    status: RefCell<Option<SelectableRegionSelectionStatusNotifier>>,
    links: [LayerLink; 2],
    changes: DependencySource,
}

impl SurfaceHandles {
    fn bind(
        &self,
        selectable: &Rc<dyn Selectable>,
        status: SelectableRegionSelectionStatusNotifier,
    ) {
        if self.status.borrow().as_ref() != Some(&status) {
            self.clear_drags();
            self.status.replace(Some(status));
        }
        let current = self.selectable.borrow().as_ref().and_then(Weak::upgrade);
        if current
            .as_ref()
            .is_some_and(|old| Rc::ptr_eq(old, selectable))
        {
            return;
        }
        self.detach();
        self.selectable.replace(Some(Rc::downgrade(selectable)));
    }

    fn detach(&self) {
        self.set_shown(false);
        if self
            .endpoints
            .replace([None, None])
            .iter()
            .any(Option::is_some)
        {
            let selectable = self.selectable.borrow().as_ref().and_then(Weak::upgrade);
            if let Some(selectable) = selectable {
                selectable.push_handle_layers(None, None);
            }
            self.changes.notify();
        }
    }

    fn update(&self, selectable: &dyn Selectable, geometry: &crate::SelectionGeometry) {
        let points = if geometry.has_selection() {
            [geometry.start_selection_point, geometry.end_selection_point].map(|point| {
                point.filter(|value| {
                    value.local_position.x.is_finite() && value.local_position.y.is_finite()
                })
            })
        } else {
            [None, None]
        };
        let old = self.endpoints.replace(points);
        if old.map(|point| point.is_some()) != points.map(|point| point.is_some()) {
            selectable.push_handle_layers(
                points[0].map(|_| self.links[0].clone()),
                points[1].map(|_| self.links[1].clone()),
            );
        }
        if old != points {
            for (endpoint, point) in points.iter().enumerate() {
                if point.is_none() {
                    self.end_drag(endpoint);
                }
            }
            self.changes.notify();
        }
    }

    fn set_shown(&self, shown: bool) {
        if !shown {
            self.clear_drags();
        }
        if self.shown.replace(shown) != shown {
            self.changes.notify();
        }
    }

    fn clear_drags(&self) {
        self.update_lens(None);
        for edge in &self.drag_edges {
            edge.clear();
        }
        if self
            .active_grips
            .replace([None, None])
            .iter()
            .any(Option::is_some)
        {
            self.finalize_drag_status();
        }
    }

    fn finalize_drag_status(&self) {
        let status = self.status.borrow().clone();
        if let Some(status) = status {
            status.finalize();
        }
    }

    fn end_drag(&self, endpoint: usize) {
        self.drag_edges[endpoint].clear();
        let mut positions = self.active_grips.get();
        let was_dragging = positions[endpoint].take().is_some();
        self.active_grips.set(positions);
        if was_dragging && positions.iter().all(Option::is_none) {
            self.update_lens(None);
            self.finalize_drag_status();
        }
    }

    fn grip_anchor(&self, endpoint: usize) -> Option<Offset> {
        self.links[endpoint]
            .leader_transform()
            .map(|transform| transform.transform_point(Offset::ZERO))
            .filter(|point| point.x.is_finite() && point.y.is_finite())
    }

    fn permits_grip(&self, endpoint: usize, platform: TargetPlatform) -> bool {
        let serial = cfg!(target_arch = "wasm32")
            || matches!(platform, TargetPlatform::Ios | TargetPlatform::MacOs);
        self.shown.get()
            && (!serial || !self.active_grips.get()[1 - endpoint].is_some_and(|grip| grip.is_touch))
    }

    fn begin_drag(&self, endpoint: usize, anchor: Option<Offset>, is_touch: bool) {
        self.end_drag(endpoint);
        let mut grips = self.active_grips.get();
        grips[endpoint] = anchor.map(|position| ActiveGrip { position, is_touch });
        self.active_grips.set(grips);
    }

    fn rebase_non_touch_grip(&self, endpoint: usize) {
        // Pan updates for a non-touch handle are initialized from the
        // current endpoint each time in Flutter. This is not a new contact:
        // leave any scheduled edge retry in the same generation.
        let Some(position) = self.grip_anchor(endpoint) else {
            self.end_drag(endpoint);
            return;
        };
        let mut grips = self.active_grips.get();
        if let Some(grip) = &mut grips[endpoint] {
            grip.position = position;
        }
        self.active_grips.set(grips);
    }

    fn move_drag(&self, endpoint: usize, delta: Offset) -> Option<Offset> {
        let mut grips = self.active_grips.get();
        let grip = grips[endpoint].as_mut()?;
        grip.position = grip.position + delta;
        let position = grip.position;
        self.active_grips.set(grips);
        Some(position)
    }

    fn touch_drag_endpoints(&self) -> Option<[Offset; 2]> {
        if !self
            .active_grips
            .get()
            .into_iter()
            .flatten()
            .any(|grip| grip.is_touch)
        {
            return None;
        }
        let [start, end] = self
            .endpoints
            .get()
            .map(|point| point.map(|point| point.local_position));
        let start = start.or(end)?;
        let end = end.unwrap_or(start);
        // SelectionOverlay compares endpoints in local vertical order.
        // Changing line height or moving the entire follower isn't an edge change.
        Some(if start.y > end.y {
            [end, start]
        } else {
            [start, end]
        })
    }

    fn update_lens(&self, gesture: Option<(usize, Offset)>) {
        if self.lens_gesture.replace(gesture) != gesture {
            self.changes.notify();
        }
    }

    fn host(
        self: &Rc<Self>,
        child: Widget,
        build: TextSelectionHandleBuilder,
        magnifier: TextMagnifierConfiguration,
        participant: Participant,
    ) -> Widget {
        let handles = self.clone();
        Builder::new(move |context| {
            let _ = handles.changes.track();
            let points = handles.endpoints.get();
            let mut children = vec![child.clone()];
            for (index, point) in points.into_iter().enumerate() {
                if let Some(point) = point {
                    children.push(
                        Positioned::builder()
                            .left(point.local_position.x)
                            .top(point.local_position.y)
                            .child(CompositedTransformTarget::new(
                                handles.links[index].clone(),
                                SizedBox::shrink(),
                            ))
                            .build()
                            .into(),
                    );
                }
            }
            let content = Stack::new(children)
                .fit(StackFit::Passthrough)
                .clip_behavior(Clip::None);
            let direction = context.text_direction().unwrap_or(TextDirection::Ltr);
            let links = handles.links.clone();
            let build = build.clone();
            let magnifier = magnifier.clone();
            let lens_gesture = handles.lens_gesture.get();
            let participant = participant.clone();
            OverlayPortal::new(content)
                .role(TransientRole::ContextMenu)
                .dismiss_policy(TransientDismissPolicy {
                    outside_pointer: false,
                    escape: false,
                    back: false,
                    focus_loss: false,
                    parent_deactivation: true,
                })
                .show(handles.shown.get() && points.iter().any(Option::is_some))
                .overlay_child_geometry_builder(move |context, geometry| {
                    let Some(geometry) = geometry else {
                        return SizedBox::shrink().into();
                    };
                    let overlay_to_view = geometry
                        .view_to_overlay
                        .and_then(|transform| transform.inverse());
                    let mut followers: Vec<Widget> = points
                        .into_iter()
                        .enumerate()
                        .filter_map(|(index, point)| {
                            let point = point?;
                            let overlay_anchor = geometry
                                .anchor_transform
                                .transform_point(point.local_position);
                            let anchor = overlay_to_view.map_or(overlay_anchor, |transform| {
                                transform.transform_point(overlay_anchor)
                            });
                            let handle = TextSelectionHandle {
                                handle_type: point.handle_type,
                                anchor,
                                line_height: point.line_height,
                                direction,
                            };
                            let layout = TextSelectionHandleLayout::standard(handle.handle_type);
                            let interactive = layout.interactive_rect(Offset::ZERO);
                            let artwork = Center::new(
                                SizedBox::new()
                                    .width(layout.size.width)
                                    .height(layout.size.height)
                                    .child(build(context, &handle)),
                            );
                            let callbacks = participant.handle_pan(index);
                            let gesture = RawGestureDetector::new(artwork)
                                .behavior(HitTestBehavior::Translucent)
                                .exclude_from_semantics(true)
                                .gesture(GestureRecognizerFactoryWithHandlers::new(
                                    PanGestureRecognizer::default,
                                    move |recognizer| recognizer.set_callbacks(callbacks.clone()),
                                ));
                            let follower =
                                CompositedTransformFollower::new(links[index].clone(), gesture)
                                    .show_when_unlinked(false)
                                    .offset(interactive.origin);
                            Some(
                                Widget::from(
                                    Positioned::builder()
                                        .left(0.)
                                        .top(0.)
                                        .width(interactive.size.width)
                                        .height(interactive.size.height)
                                        .child(follower)
                                        .build(),
                                )
                                .with_key(if index == 0 {
                                    "start handle"
                                } else {
                                    "end handle"
                                }),
                            )
                        })
                        .collect();
                    if let Some((endpoint, gesture)) = lens_gesture
                        && let Some(point) = points[endpoint]
                    {
                        let overlay_origin =
                            geometry.anchor_transform.transform_point(Offset::ZERO);
                        let field_origin = overlay_to_view.map_or(overlay_origin, |transform| {
                            transform.transform_point(overlay_origin)
                        });
                        let field_bounds =
                            Rect::from_origin_size(field_origin, geometry.info.child_size);
                        let caret_rect = Rect::from_origin_size(
                            field_origin + point.local_position
                                - Offset::new(0., point.line_height),
                            Size::new(0., point.line_height),
                        );
                        if let Some(lens) = magnifier.build(MagnifierInfo {
                            global_gesture_position: gesture,
                            current_line_boundaries: field_bounds,
                            caret_rect,
                            field_bounds,
                        }) {
                            let lens = Widget::from(IgnorePointer::new(
                                Stack::new([lens])
                                    .fit(StackFit::Expand)
                                    .clip_behavior(Clip::None),
                            ))
                            .with_key("custom selection magnifier");
                            if magnifier.displays_handles_in_magnifier() {
                                followers.push(lens);
                            } else {
                                followers.insert(0, lens);
                            }
                        }
                    }
                    Stack::new(followers)
                        .fit(StackFit::Expand)
                        .clip_behavior(Clip::None)
                        .into()
                })
                .into()
        })
        .into()
    }
}

#[derive(Clone)]
struct Participant {
    selectable: Rc<dyn Selectable>,
    controller: SelectionAreaController,
    focus_node: FocusNode,
    platform: TargetPlatform,
    pointer: Rc<SurfacePointer>,
    handles: Option<Rc<SurfaceHandles>>,
    haptics: Option<crate::tree::HapticFeedbackSink>,
    magnifier_enabled: bool,
    menu: Rc<SurfaceMenu>,
}

pub(crate) struct CustomSelectionKeyboard(Participant);

impl CustomSelectionKeyboard {
    pub(crate) fn select_all(&self) {
        self.0.event(SelectionEvent::Clear);
        self.0.event(SelectionEvent::SelectAll);
        self.0.begin();
        self.0.finish();
    }

    pub(crate) fn selected_content(&self) -> Option<SelectedContent> {
        self.0.selectable.selected_content()
    }

    pub(crate) fn extend(&self, forward: bool, granularity: TextGranularity) {
        self.0.pointer.keyboard_column.set(None);
        let Some((is_end, _)) = self.extending_edge(forward) else {
            return;
        };
        self.publish_extension(SelectionEvent::GranularlyExtend {
            forward,
            is_end,
            granularity,
        });
    }

    pub(crate) fn extend_vertically(&self, forward: bool, transform: Matrix4) {
        let Some((is_end, point)) = self.extending_edge(forward) else {
            return;
        };
        let column = &self.0.pointer.keyboard_column;
        let local_x = column.get().unwrap_or_else(|| {
            column.set(Some(point.x));
            point.x
        });
        let dx = transform
            .transform_point(Point64::new(f64::from(local_x), 0.))
            .x as f32;
        if dx.is_finite() {
            self.publish_extension(SelectionEvent::DirectionallyExtend {
                dx,
                is_end,
                direction: if forward {
                    crate::SelectionExtendDirection::NextLine
                } else {
                    crate::SelectionExtendDirection::PreviousLine
                },
            });
        }
    }

    fn extending_edge(&self, forward: bool) -> Option<(bool, Offset)> {
        let geometry = self.0.controller.selection_geometry();
        if !geometry.has_selection() {
            return None;
        }
        let start = geometry.start_selection_point?.local_position;
        let end = geometry.end_selection_point?.local_position;
        let edge = &self.0.pointer.keyboard_end;
        let is_end = edge.get().unwrap_or_else(|| {
            let reversed = start.y > end.y || (start.y == end.y && start.x > end.x);
            let is_end = forward != reversed;
            edge.set(Some(is_end));
            is_end
        });
        Some((is_end, if is_end { end } else { start }))
    }

    fn publish_extension(&self, event: SelectionEvent) {
        self.0.event(event);
        let status = self.0.controller.selection_status_notifier();
        status.mark_changing();
        status.finalize();
    }
}

impl Participant {
    fn event(&self, event: SelectionEvent) -> SelectionResult {
        if matches!(
            event,
            SelectionEvent::Clear
                | SelectionEvent::SelectWord { .. }
                | SelectionEvent::SelectParagraph { .. }
                | SelectionEvent::SelectAll
        ) {
            self.pointer.edge.clear();
        }
        if event == SelectionEvent::Clear
            && let Some(handles) = &self.handles
        {
            handles.set_shown(false);
        }
        if event == SelectionEvent::Clear {
            self.pointer.keyboard_end.set(None);
            self.pointer.keyboard_column.set(None);
            self.menu.hide();
        }
        let result = self.selectable.dispatch_selection_event(event);
        let mut details = self.selectable.selection_details();
        details.geometry.status = details.status;
        if let Some(handles) = &self.handles {
            handles.update(&*self.selectable, &details.geometry);
        }
        let content = self
            .selectable
            .selected_content()
            .map(|value| value.plain_text);
        self.controller.set_selection_snapshot(
            content.unwrap_or_default(),
            details.range,
            details.geometry,
        );
        result
    }

    fn deferred_edge(&self, target: DeferredEdgeTarget) -> &DeferredEdge {
        match target {
            DeferredEdgeTarget::Pointer => &self.pointer.edge,
            DeferredEdgeTarget::Handle(index) => &self.handles.as_ref().unwrap().drag_edges[index],
        }
    }

    fn dispatch_deferred_edge(&self, target: DeferredEdgeTarget, generation: u64) {
        let edge = self.deferred_edge(target);
        if edge.generation.get() != generation {
            return;
        }
        edge.queued.set(false);
        let Some(event) = edge.latest.get() else {
            return;
        };
        let touch_geometry = match (target, self.platform, &self.haptics) {
            (DeferredEdgeTarget::Handle(_), TargetPlatform::Android, Some(_)) => self
                .handles
                .as_ref()
                .and_then(|handles| handles.touch_drag_endpoints()),
            _ => None,
        };
        let result = self.event(event);
        if let Some(before) = touch_geometry
            && let Some(after) = self
                .handles
                .as_ref()
                .and_then(|handles| handles.touch_drag_endpoints())
            && before != after
        {
            self.selection_click();
        }
        if result != SelectionResult::Pending
            || edge.generation.get() != generation
            || edge.queued.replace(true)
        {
            return;
        }
        // The selectable may be scrolling to its next layout. Match
        // Flutter: don't request extra frames just to retry, and coalesce
        // all newer samples into the one already scheduled for this edge.
        let participant = self.clone();
        incular_animation::scheduler::add_post_frame_callback(move |_| {
            participant.dispatch_deferred_edge(target, generation);
        });
    }

    fn queue_edge(&self, target: DeferredEdgeTarget, event: SelectionEvent) {
        let edge = self.deferred_edge(target);
        if edge.latest.replace(Some(event)) == Some(event)
            && matches!(target, DeferredEdgeTarget::Pointer)
        {
            return;
        }
        if !edge.queued.get() {
            self.dispatch_deferred_edge(target, edge.generation.get());
        }
    }

    fn finish_handle_gesture(&self, endpoint: usize) {
        let handles = self.handles.as_ref().unwrap();
        let was_permitted = handles.permits_grip(endpoint, self.platform);
        handles.end_drag(endpoint);
        if was_permitted {
            // Ending an admitted grip stops continuous updates on both
            // edges, but does not release an independently held contact.
            for edge in &handles.drag_edges {
                edge.clear();
            }
            self.finish();
        }
    }

    fn handle_pan(&self, endpoint: usize) -> GestureCallbacks {
        let handles = self
            .handles
            .as_ref()
            .expect("handle pan needs its mounted anchors");
        let start = handles.clone();
        let update = self.clone();
        let end = self.clone();
        let cancel = handles.clone();
        let platform = self.platform;
        let magnifier_enabled = self.magnifier_enabled;
        let mut callbacks = GestureCallbacks {
            drag_start_behavior: DragStartBehavior::Start,
            on_pan_start: Some(Rc::new(move |details| {
                if start.permits_grip(endpoint, platform) {
                    // The drag moves the line endpoint, not the finger's
                    // grip in the enlarged hit box.
                    let grip = start.grip_anchor(endpoint);
                    start.begin_drag(
                        endpoint,
                        grip,
                        details.kind == Some(PointerDeviceKind::Touch),
                    );
                    if magnifier_enabled && grip.is_some() {
                        start.update_lens(Some((endpoint, details.global_position)));
                    }
                }
            })),
            on_pan_update: Some(Rc::new(move |details| {
                let handles = update.handles.as_ref().unwrap();
                if !handles.permits_grip(endpoint, platform) {
                    return;
                }
                if handles.active_grips.get()[endpoint].is_none() {
                    // A contact that was blocked by the opposite grip
                    // starts at the current tip, ignoring blocked motion.
                    handles.begin_drag(
                        endpoint,
                        handles.grip_anchor(endpoint),
                        details.kind == PointerDeviceKind::Touch,
                    );
                } else if details.kind != PointerDeviceKind::Touch {
                    handles.rebase_non_touch_grip(endpoint);
                }
                let (Some(point), Some(position)) = (
                    handles.endpoints.get()[endpoint],
                    handles.move_drag(endpoint, details.delta),
                ) else {
                    return;
                };
                let generation = handles.drag_edges[endpoint].generation.get();
                update.queue_edge(
                    DeferredEdgeTarget::Handle(endpoint),
                    SelectionEvent::CharacterEdgeUpdate {
                        position: position - Offset::new(0., point.line_height / 2.),
                        is_end: endpoint == 1,
                    },
                );
                // Dispatch may clear the geometry. Do not reenter the
                // changing state for a retired drag.
                if handles.drag_edges[endpoint].generation.get() == generation {
                    if magnifier_enabled {
                        handles.update_lens(Some((endpoint, details.global_position)));
                    }
                    update.begin();
                }
            })),
            on_pan_end: Some(Rc::new(move |_| end.finish_handle_gesture(endpoint))),
            on_pan_cancel: Some(Rc::new(move || cancel.end_drag(endpoint))),
            ..GestureCallbacks::default()
        };
        callbacks.set_supported_devices([
            PointerDeviceKind::Touch,
            PointerDeviceKind::Stylus,
            PointerDeviceKind::Unknown,
        ]);
        callbacks
    }

    fn show_handles(&self) {
        if let Some(handles) = &self.handles {
            handles.set_shown(true);
            handles.update(&*self.selectable, &self.controller.selection_geometry());
        }
    }

    fn edge(&self, position: Offset, is_end: bool, by_word: bool) {
        self.event(if by_word {
            SelectionEvent::WordEdgeUpdate { position, is_end }
        } else {
            SelectionEvent::CharacterEdgeUpdate { position, is_end }
        });
    }

    fn collapse(&self, position: Offset) {
        if let Some(handles) = &self.handles {
            handles.set_shown(false);
        }
        self.edge(position, false, false);
        self.edge(position, true, false);
    }

    fn begin(&self) {
        self.controller.selection_status_notifier().mark_changing();
    }

    fn finish(&self) {
        self.pointer.edge.clear();
        self.controller.selection_status_notifier().finalize();
    }

    fn secondary_press(&self, details: TapDownDetails, paint_transform: Option<Matrix4>) {
        self.focus_node.request_focus();
        let position = details.global_position;
        if self.menu.host.is_shown()
            && (self.platform == TargetPlatform::Linux
                || (self.platform == TargetPlatform::MacOs
                    && self.menu.last_secondary.get() == Some(position)))
        {
            self.menu.hide();
            if let Some(handles) = &self.handles {
                handles.set_shown(false);
            }
            return;
        }
        if matches!(self.platform, TargetPlatform::Ios | TargetPlatform::MacOs) {
            self.event(SelectionEvent::SelectWord { position });
        } else {
            let inside = self
                .controller
                .selection_geometry()
                .selection_rects
                .iter()
                .any(|rect| {
                    let x = f64::from(rect.origin.x);
                    let y = f64::from(rect.origin.y);
                    let rect = Rect64::new(
                        x,
                        y,
                        x + f64::from(rect.size.width),
                        y + f64::from(rect.size.height),
                    );
                    let (rect, point) = match paint_transform {
                        Some(transform) => (transform.transform_rect(rect), position),
                        None => (rect, details.local_position),
                    };
                    rect.contains(Point64::new(f64::from(point.x), f64::from(point.y)))
                });
            if inside && self.platform != TargetPlatform::Linux {
                self.show_handles();
                self.menu.show(position, &self.controller);
                return;
            }
            if !inside {
                self.pointer.edge.clear();
                self.collapse(position);
            }
        }
        self.begin();
        self.finish();
        self.show_handles();
        self.menu.show(position, &self.controller);
    }

    fn count(&self, count: u32, mouse: bool) -> u32 {
        let count = count.max(1);
        match self.platform {
            TargetPlatform::Android | TargetPlatform::Fuchsia if !mouse => 1 + (count - 1) % 2,
            TargetPlatform::Android | TargetPlatform::Fuchsia | TargetPlatform::Linux => {
                1 + (count - 1) % 3
            }
            _ => count.min(3),
        }
    }

    fn tap_and_drag(&self, mouse: bool) -> TapAndDragCallbacks {
        let down = self.clone();
        let up = self.clone();
        let start = self.clone();
        let update = self.clone();
        let end = self.clone();
        let cancel = self.clone();
        TapAndDragCallbacks {
            on_tap_down: Some(Rc::new(move |event| {
                down.menu.hide();
                match down.count(event.consecutive_tap_count, mouse) {
                    1 => {
                        down.focus_node.request_focus();
                        if down.platform.is_desktop() {
                            down.event(SelectionEvent::Clear);
                            down.collapse(event.global_position);
                            down.begin();
                        }
                    }
                    2 => {
                        down.event(SelectionEvent::SelectWord {
                            position: event.global_position,
                        });
                        down.begin();
                        if !mouse && down.platform == TargetPlatform::Ios {
                            down.show_handles();
                        }
                    }
                    3 if mouse || down.platform.is_desktop() => {
                        down.event(SelectionEvent::SelectParagraph {
                            position: event.global_position,
                            absorb: false,
                        });
                        down.begin();
                    }
                    _ => {}
                }
            })),
            on_tap_up: Some(Rc::new(move |event| {
                if !up.platform.is_desktop() && up.count(event.consecutive_tap_count, mouse) == 1 {
                    up.collapse(event.global_position);
                }
                if !mouse
                    && up.count(event.consecutive_tap_count, false) == 2
                    && !up.platform.is_desktop()
                {
                    up.show_handles();
                }
                up.finish();
            })),
            on_drag_start: Some(Rc::new(move |event| {
                if mouse && start.count(event.consecutive_tap_count, true) == 1 {
                    start.edge(event.global_position, false, false);
                    start.begin();
                }
            })),
            on_drag_update: Some(Rc::new(move |event| {
                match update.count(event.consecutive_tap_count, mouse) {
                    1 if mouse => update.queue_edge(
                        DeferredEdgeTarget::Pointer,
                        SelectionEvent::CharacterEdgeUpdate {
                            position: event.global_position,
                            is_end: true,
                        },
                    ),
                    2 => update.queue_edge(
                        DeferredEdgeTarget::Pointer,
                        SelectionEvent::WordEdgeUpdate {
                            position: event.global_position,
                            is_end: true,
                        },
                    ),
                    _ => return,
                }
                update.begin();
            })),
            on_drag_end: Some(Rc::new(move |_| end.finish())),
            on_cancel: Some(Rc::new(move || {
                cancel.event(SelectionEvent::Clear);
                cancel.finish();
            })),
            ..TapAndDragCallbacks::default()
        }
    }

    fn selection_click(&self) {
        if let Some(haptics) = &self.haptics {
            haptics.emit(HapticFeedbackType::SelectionClick);
        }
    }

    fn long_press(&self) -> GestureCallbacks {
        let start = self.clone();
        let update = self.clone();
        let end = self.clone();
        let cancel = self.clone();
        let mut callbacks = GestureCallbacks {
            on_long_press_start: Some(Rc::new(move |event| {
                start.selection_click();
                start.focus_node.request_focus();
                start.event(SelectionEvent::SelectWord {
                    position: event.global_position,
                });
                start.begin();
                if start.platform != TargetPlatform::Android {
                    start.show_handles();
                }
            })),
            on_long_press_move_update: Some(Rc::new(move |event| {
                update.edge(event.global_position, true, true);
                update.begin();
            })),
            on_long_press_end: Some(Rc::new(move |_| {
                if end.platform == TargetPlatform::Android {
                    end.show_handles();
                }
                end.finish();
            })),
            on_long_press_cancel: Some(Rc::new(move || cancel.finish())),
            ..GestureCallbacks::default()
        };
        callbacks.set_supported_devices([
            PointerDeviceKind::Touch,
            PointerDeviceKind::Stylus,
            PointerDeviceKind::InvertedStylus,
        ]);
        callbacks
    }
}

impl SelectableSurface {
    fn build(&self, mounted: &MountedSurface, context: &crate::BuildContext<'_>) -> Widget {
        mounted
            .menu
            .builder
            .replace(self.secondary_menu_builder.clone());
        if self.secondary_menu_builder.is_none() {
            mounted.menu.hide();
        }
        let handles = if self.handle_builder.is_some() {
            Some(
                mounted
                    .handles
                    .borrow_mut()
                    .get_or_insert_with(|| Rc::new(SurfaceHandles::default()))
                    .clone(),
            )
        } else {
            let previous = mounted.handles.borrow_mut().take();
            if let Some(previous) = previous {
                previous.detach();
            }
            None
        };
        mounted.pointer.bind(
            &self.selectable,
            self.controller.selection_status_notifier(),
        );
        if let Some(handles) = &handles {
            handles.bind(
                &self.selectable,
                self.controller.selection_status_notifier(),
            );
        }
        let participant = Participant {
            selectable: self.selectable.clone(),
            controller: self.controller.clone(),
            focus_node: self.focus_node.clone(),
            platform: self.platform,
            pointer: mounted.pointer.clone(),
            handles: handles.clone(),
            haptics: context.haptic_feedback(),
            magnifier_enabled: self.magnifier.has_builder(),
            menu: mounted.menu.clone(),
        };
        let touch_callbacks = participant.tap_and_drag(false);
        let long_press = participant.long_press();
        let eager_touch_drag = participant.platform != TargetPlatform::Ios;
        let touch = RawGestureDetector::new(self.child.clone())
            .behavior(HitTestBehavior::Translucent)
            .exclude_from_semantics(true)
            .gesture(GestureRecognizerFactoryWithHandlers::new(
                move || {
                    ArenaGestureRecognizer::new(
                        TapAndDragGestureRecognizer::horizontal_drag()
                            .supported_devices([
                                PointerDeviceKind::Touch,
                                PointerDeviceKind::Stylus,
                                PointerDeviceKind::InvertedStylus,
                                PointerDeviceKind::Trackpad,
                                PointerDeviceKind::Unknown,
                            ])
                            .drag_start_behavior(DragStartBehavior::Down)
                            .eager_victory_on_drag(eager_touch_drag),
                    )
                },
                move |recognizer| {
                    recognizer
                        .recognizer_mut()
                        .set_callbacks(touch_callbacks.clone())
                },
            ))
            .gesture(GestureRecognizerFactoryWithHandlers::new(
                || {
                    ArenaGestureRecognizer::new(LongPressGestureRecognizer::new(
                        GestureCallbacks::default(),
                    ))
                },
                move |recognizer| {
                    recognizer
                        .recognizer_mut()
                        .set_callbacks(long_press.clone())
                },
            ));
        let mouse_callbacks = participant.tap_and_drag(true);
        let mouse = RawGestureDetector::new(touch)
            .behavior(HitTestBehavior::Translucent)
            .exclude_from_semantics(true)
            .gesture(GestureRecognizerFactoryWithHandlers::new(
                || {
                    ArenaGestureRecognizer::new(
                        TapAndDragGestureRecognizer::pan()
                            .supported_devices([PointerDeviceKind::Mouse])
                            .drag_start_behavior(DragStartBehavior::Down),
                    )
                },
                move |recognizer| {
                    recognizer
                        .recognizer_mut()
                        .set_callbacks(mouse_callbacks.clone())
                },
            ));
        let secondary = participant.clone();
        let unprojected = participant.clone();
        let mouse = Widget::environment_scope(
            crate::gestures::SecondaryTapPaintTarget(Rc::new(move |details, transform| {
                secondary.secondary_press(details, transform);
            })),
            GestureDetector::new(mouse)
                .behavior(HitTestBehavior::Translucent)
                .exclude_from_semantics(true)
                .on_secondary_tap_down(move |details| unprojected.secondary_press(details, None))
                .into(),
        );
        let activity = context.find::<crate::tree::SelectionFocusActivity>();
        let selection = participant.clone();
        let child = Widget::from(
            Focus::new(mouse)
                .node(participant.focus_node.clone())
                .on_focus_change(move |focused| {
                    if !focused && activity.as_ref().is_none_or(|activity| activity.0.get()) {
                        // Let the receiver clear its own highlight first.
                        // Resetting the published snapshot alone would leave
                        // a custom render object's range intact.
                        selection.event(SelectionEvent::Clear);
                        selection.begin();
                        selection.finish();
                    }
                }),
        );
        let child = Widget::environment_scope(CustomSelectionKeyboard(participant.clone()), child);
        let child = match (handles, self.handle_builder.clone()) {
            (Some(handles), Some(builder)) => {
                handles.host(child, builder, self.magnifier.clone(), participant)
            }
            _ => child,
        };
        mounted.menu.host.host_view_menu(child)
    }
}

impl From<SelectableSurface> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(value: SelectableSurface) -> Self {
        Widget::with_mounted_value_lifecycle(
            MountedSurface::default,
            move |mounted, context| value.build(mounted, context),
            |mounted| {
                mounted.menu.hide();
                mounted.pointer.detach();
                let handles = mounted.handles.borrow_mut().take();
                if let Some(handles) = handles {
                    handles.detach();
                }
            },
            |_| {},
        )
    }
}
