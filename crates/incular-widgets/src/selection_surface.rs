//! Selection gestures for one application-defined selectable surface.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use incular_config::{Clip, StackFit, TargetPlatform};
use incular_core::{
    DragStartBehavior, Offset, PointerDeviceKind, TextDirection, reactivity::DependencySource,
};
use incular_gestures::{
    ArenaGestureRecognizer, GestureCallbacks, GestureRecognizerFactoryWithHandlers,
    LongPressGestureRecognizer, PanGestureRecognizer, TapAndDragCallbacks,
    TapAndDragGestureRecognizer,
};
use incular_rendering::LayerLink;

use crate::{
    Builder, Center, CompositedTransformFollower, CompositedTransformTarget, Focus, FocusNode,
    HitTestBehavior, OverlayPortal, Positioned, RawGestureDetector,
    SelectableRegionSelectionStatusNotifier, SelectedContent, SelectionAreaController,
    SelectionDetails, SelectionEvent, SelectionPoint, SelectionResult, SizedBox, Stack,
    TextSelectionHandle, TextSelectionHandleBuilder, TextSelectionHandleLayout,
    TransientDismissPolicy, TransientRole, Widget,
};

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
/// text after dispatch. A caller may opt in to interactive selection handles.
/// Toolbars and traversal across multiple selectable surfaces are not managed
/// by this widget.
#[derive(Clone)]
pub struct SelectableSurface {
    child: Widget,
    selectable: Rc<dyn Selectable>,
    controller: SelectionAreaController,
    focus_node: FocusNode,
    platform: TargetPlatform,
    handle_builder: Option<TextSelectionHandleBuilder>,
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

    #[must_use]
    pub fn platform(mut self, platform: TargetPlatform) -> Self {
        self.platform = platform;
        self
    }
}

#[derive(Clone, Copy)]
struct HandleDrag {
    generation: u64,
    position: Offset,
    edge: Offset,
    retry_queued: bool,
}

#[derive(Default)]
struct SurfaceHandles {
    endpoints: Cell<[Option<SelectionPoint>; 2]>,
    selectable: RefCell<Option<Weak<dyn Selectable>>>,
    shown: Cell<bool>,
    drags: Cell<[Option<HandleDrag>; 2]>,
    drag_generation: Cell<u64>,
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
                    self.set_drag(endpoint, None);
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
        if self.drags.replace([None, None]).iter().any(Option::is_some) {
            self.finalize_drag_status();
        }
    }

    fn finalize_drag_status(&self) {
        let status = self.status.borrow().clone();
        if let Some(status) = status {
            status.finalize();
        }
    }

    fn set_drag(&self, endpoint: usize, drag: Option<HandleDrag>) {
        let mut drags = self.drags.get();
        let was_dragging = drags[endpoint].is_some();
        drags[endpoint] = drag;
        self.drags.set(drags);
        if was_dragging && drags.iter().all(Option::is_none) {
            self.finalize_drag_status();
        }
    }

    fn begin_drag(&self, endpoint: usize, anchor: Option<Offset>) {
        let drag = anchor.map(|position| {
            let generation = self.drag_generation.get().wrapping_add(1);
            self.drag_generation.set(generation);
            HandleDrag {
                generation,
                position,
                edge: position,
                retry_queued: false,
            }
        });
        self.set_drag(endpoint, drag);
    }

    fn host(
        self: &Rc<Self>,
        child: Widget,
        build: TextSelectionHandleBuilder,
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
            let participant = participant.clone();
            OverlayPortal::new(content)
                .role(TransientRole::ContextMenu)
                .dismiss_policy(TransientDismissPolicy {
                    outside_pointer: false,
                    escape: false,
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
                    let followers = points.into_iter().enumerate().filter_map(|(index, point)| {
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
                    });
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
    handles: Option<Rc<SurfaceHandles>>,
}

impl Participant {
    fn event(&self, event: SelectionEvent) -> SelectionResult {
        if event == SelectionEvent::Clear
            && let Some(handles) = &self.handles
        {
            handles.set_shown(false);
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

    fn dispatch_handle_edge(&self, endpoint: usize, generation: u64) {
        let handles = self.handles.as_ref().unwrap();
        let Some(mut drag) =
            handles.drags.get()[endpoint].filter(|drag| drag.generation == generation)
        else {
            return;
        };
        drag.retry_queued = false;
        handles.set_drag(endpoint, Some(drag));
        if self.event(SelectionEvent::CharacterEdgeUpdate {
            position: drag.edge,
            is_end: endpoint == 1,
        }) != SelectionResult::Pending
        {
            return;
        }
        let Some(mut drag) = handles.drags.get()[endpoint]
            .filter(|drag| drag.generation == generation && !drag.retry_queued)
        else {
            return;
        };
        drag.retry_queued = true;
        handles.set_drag(endpoint, Some(drag));

        // A selectable that is still doing layout may need another frame.
        // Do not enqueue more than one callback per edge or ask the idle
        // host for frames on its behalf. A new gesture gets a new token.
        let participant = self.clone();
        incular_animation::scheduler::add_post_frame_callback(move |_| {
            participant.dispatch_handle_edge(endpoint, generation);
        });
    }

    fn handle_pan(&self, endpoint: usize) -> GestureCallbacks {
        let handles = self
            .handles
            .as_ref()
            .expect("handle pan needs its mounted anchors");
        let start = handles.clone();
        let update = self.clone();
        let end = handles.clone();
        let cancel = handles.clone();
        let mut callbacks = GestureCallbacks {
            drag_start_behavior: DragStartBehavior::Start,
            on_pan_start: Some(Rc::new(move |_| {
                // The drag moves the line endpoint, not the finger's grip in
                // the enlarged hit box. Use the leader's current view position.
                let anchor = start.links[endpoint]
                    .leader_transform()
                    .map(|transform| transform.transform_point(Offset::ZERO))
                    .filter(|point| point.x.is_finite() && point.y.is_finite());
                start.begin_drag(endpoint, anchor);
            })),
            on_pan_update: Some(Rc::new(move |details| {
                let handles = update.handles.as_ref().unwrap();
                let (Some(mut drag), Some(point)) = (
                    handles.drags.get()[endpoint],
                    handles.endpoints.get()[endpoint],
                ) else {
                    return;
                };
                drag.position = drag.position + details.delta;
                drag.edge = drag.position - Offset::new(0., point.line_height / 2.);
                handles.set_drag(endpoint, Some(drag));
                if !drag.retry_queued {
                    update.dispatch_handle_edge(endpoint, drag.generation);
                }
                // Dispatch may clear the geometry. Do not reenter the
                // changing state for a retired drag.
                if handles.drags.get()[endpoint]
                    .is_some_and(|active| active.generation == drag.generation)
                {
                    update.begin();
                }
            })),
            on_pan_end: Some(Rc::new(move |_| end.set_drag(endpoint, None))),
            on_pan_cancel: Some(Rc::new(move || cancel.set_drag(endpoint, None))),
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
        self.controller.selection_status_notifier().finalize();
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
                    1 if mouse => update.edge(event.global_position, true, false),
                    2 => update.edge(event.global_position, true, true),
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

    fn long_press(&self) -> GestureCallbacks {
        let start = self.clone();
        let update = self.clone();
        let end = self.clone();
        let cancel = self.clone();
        let mut callbacks = GestureCallbacks {
            on_long_press_start: Some(Rc::new(move |event| {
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
    fn build(&self, handles: Option<Rc<SurfaceHandles>>) -> Widget {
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
            handles: handles.clone(),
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
        let child = Widget::from(Focus::new(mouse).node(participant.focus_node.clone()));
        match (handles, self.handle_builder.clone()) {
            (Some(handles), Some(builder)) => handles.host(child, builder, participant),
            _ => child,
        }
    }
}

impl From<SelectableSurface> for Widget {
    fn from(value: SelectableSurface) -> Self {
        if value.handle_builder.is_none() {
            return value.build(None);
        }
        Widget::with_mounted_value_lifecycle(
            || Rc::new(SurfaceHandles::default()),
            move |handles, _| value.build(Some(handles.clone())),
            |handles| handles.detach(),
            |_| {},
        )
    }
}
