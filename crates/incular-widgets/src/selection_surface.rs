//! Selection gestures for one application-defined selectable surface.

use std::rc::Rc;

use incular_config::TargetPlatform;
use incular_core::{DragStartBehavior, Offset, PointerDeviceKind};
use incular_gestures::{
    ArenaGestureRecognizer, GestureCallbacks, GestureRecognizerFactoryWithHandlers,
    LongPressGestureRecognizer, TapAndDragCallbacks, TapAndDragGestureRecognizer,
};

use crate::{
    Focus, FocusNode, HitTestBehavior, RawGestureDetector, SelectedContent,
    SelectionAreaController, SelectionDetails, SelectionEvent, SelectionResult, Widget,
};

/// An application-defined selectable. Event positions are in view coordinates;
/// the selection details it reports are local to its mounted surface.
pub trait Selectable {
    fn dispatch_selection_event(&self, event: SelectionEvent) -> SelectionResult;
    fn selection_details(&self) -> SelectionDetails;
    fn selected_content(&self) -> Option<SelectedContent>;
}

/// Routes selection gestures to a single custom selectable, which owns its
/// own hit-to-content mapping and highlight. This is a leaf selection
/// boundary; ordinary paragraph selection still uses `SelectableRegion`.
///
/// The supplied controller publishes the custom selection's geometry and
/// text. Toolbars, handles and traversal across multiple selectable surfaces
/// are not managed by this widget.
#[derive(Clone)]
pub struct SelectableSurface {
    child: Widget,
    selectable: Rc<dyn Selectable>,
    controller: SelectionAreaController,
    focus_node: FocusNode,
    platform: TargetPlatform,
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

    #[must_use]
    pub fn platform(mut self, platform: TargetPlatform) -> Self {
        self.platform = platform;
        self
    }
}

#[derive(Clone)]
struct Participant {
    selectable: Rc<dyn Selectable>,
    controller: SelectionAreaController,
    focus_node: FocusNode,
    platform: TargetPlatform,
}

impl Participant {
    fn event(&self, event: SelectionEvent) {
        let _ = self.selectable.dispatch_selection_event(event);
        let mut details = self.selectable.selection_details();
        details.geometry.status = details.status;
        let content = self
            .selectable
            .selected_content()
            .map(|value| value.plain_text);
        self.controller.set_selection_snapshot(
            content.unwrap_or_default(),
            details.range,
            details.geometry,
        );
    }

    fn edge(&self, position: Offset, is_end: bool, by_word: bool) {
        self.event(if by_word {
            SelectionEvent::WordEdgeUpdate { position, is_end }
        } else {
            SelectionEvent::CharacterEdgeUpdate { position, is_end }
        });
    }

    fn collapse(&self, position: Offset) {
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
            })),
            on_long_press_move_update: Some(Rc::new(move |event| {
                update.edge(event.global_position, true, true);
                update.begin();
            })),
            on_long_press_end: Some(Rc::new(move |_| end.finish())),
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

impl From<SelectableSurface> for Widget {
    fn from(value: SelectableSurface) -> Self {
        let participant = Participant {
            selectable: value.selectable,
            controller: value.controller,
            focus_node: value.focus_node,
            platform: value.platform,
        };
        let touch_callbacks = participant.tap_and_drag(false);
        let long_press = participant.long_press();
        let eager_touch_drag = participant.platform != TargetPlatform::Ios;
        let touch = RawGestureDetector::new(value.child)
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
        Focus::new(mouse).node(participant.focus_node).into()
    }
}
