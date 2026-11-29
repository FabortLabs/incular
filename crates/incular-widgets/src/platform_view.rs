//! Flutter's `PlatformViewSurface` and `PlatformViewController`
//! (`widgets/platform_view.dart`, `services/platform_views.dart`): a widget
//! that reserves layout and hit-test area for a native view and forwards
//! the pointers that land in it.
//!
//! Incular draws nothing for the view. After each frame the runtime reports
//! where every mounted view is ([`PlatformViewCommand::Place`]) together
//! with the commands its controller queued, and the host shows the native
//! view there. See [`incular_platform::PlatformViewCompositing`] for what a
//! WGPU host can and cannot composite.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, VecDeque},
    fmt,
    rc::Rc,
};

use incular_config::TextDirection;
use incular_core::{PointerPhase, Rect};
use incular_gestures::{
    GestureAction, GestureDecision, GestureRecognizer, GestureRecognizerFactoryWithHandlers,
    PointerEvent, RawPointerEvent,
};
use incular_platform::{
    PlatformViewCommand, PlatformViewId, PlatformViewPointerEvent, next_platform_view_id,
};

use crate::{HitTestBehavior, Listener, MetaData, RawGestureDetector, SizedBox, Widget};

/// Flutter's `PlatformViewHitTestBehavior`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PlatformViewHitTestBehavior {
    /// The view receives pointers in its bounds and hides what is behind it.
    #[default]
    Opaque,
    /// The view receives pointers in its bounds and so does what is behind
    /// it.
    Translucent,
    /// The view receives no pointers; what is behind it does.
    Transparent,
}

struct ControllerState {
    id: PlatformViewId,
    view_type: String,
    layout_direction: Cell<TextDirection>,
    disposed: Cell<bool>,
    commands: RefCell<VecDeque<PlatformViewCommand>>,
    gestures: RefCell<BTreeMap<u64, PlatformPointer>>,
}

#[derive(Default)]
struct PlatformPointer {
    buffered: Vec<PlatformViewPointerEvent>,
    forwarded: bool,
    finished: bool,
}

/// Flutter's `PlatformViewController`: one native view, identified by an
/// id, and the commands for it that the host has not received yet.
///
/// Clones share the view. Commands queue until the runtime of the window
/// that shows the view collects them, so a view must be mounted in a
/// [`PlatformViewSurface`] to be created on a host.
#[derive(Clone)]
pub struct PlatformViewController {
    state: Rc<ControllerState>,
}

impl PlatformViewController {
    /// Flutter `PlatformViewsService.initSurfaceAndroidView` and its
    /// siblings: a new view of the host's registered `view_type`, created
    /// with `creation_params` when it is first mounted.
    #[must_use]
    pub fn new(
        view_type: impl Into<String>,
        creation_params: Vec<u8>,
        layout_direction: TextDirection,
    ) -> Self {
        let id = next_platform_view_id();
        let view_type = view_type.into();
        let create = PlatformViewCommand::Create {
            id,
            view_type: view_type.clone(),
            creation_params,
            layout_direction,
        };
        Self {
            state: Rc::new(ControllerState {
                id,
                view_type,
                layout_direction: Cell::new(layout_direction),
                disposed: Cell::new(false),
                commands: RefCell::new(VecDeque::from([create])),
                gestures: RefCell::new(BTreeMap::new()),
            }),
        }
    }

    /// Flutter `viewId`.
    #[must_use]
    pub fn id(&self) -> PlatformViewId {
        self.state.id
    }

    /// The view factory name.
    #[must_use]
    pub fn view_type(&self) -> &str {
        &self.state.view_type
    }

    /// The layout direction last set.
    #[must_use]
    pub fn layout_direction(&self) -> TextDirection {
        self.state.layout_direction.get()
    }

    /// Whether [`Self::dispose`] was called.
    #[must_use]
    pub fn is_disposed(&self) -> bool {
        self.state.disposed.get()
    }

    /// Flutter `dispatchPointerEvent`: forwards a pointer event in the
    /// view's coordinates.
    pub fn dispatch_pointer_event(&self, event: PlatformViewPointerEvent) {
        self.queue(PlatformViewCommand::Pointer {
            id: self.state.id,
            event,
        });
    }

    /// Flutter `setLayoutDirection`. An unissued view starts in the new
    /// direction; only an already issued view needs a separate message.
    pub fn set_layout_direction(&self, direction: TextDirection) {
        if self.state.layout_direction.replace(direction) == direction || self.state.disposed.get()
        {
            return;
        }
        let mut commands = self.state.commands.borrow_mut();
        if let Some(PlatformViewCommand::Create {
            layout_direction, ..
        }) = commands.front_mut()
        {
            *layout_direction = direction;
        } else {
            commands.push_back(PlatformViewCommand::SetDirection {
                id: self.state.id,
                direction,
            });
        }
    }

    /// Flutter `clearFocus`.
    pub fn clear_focus(&self) {
        self.queue(PlatformViewCommand::ClearFocus { id: self.state.id });
    }

    /// Flutter `dispose`: the native view goes away. Later commands are
    /// dropped. A view disposed before the host received its `Create` never
    /// reaches the host.
    pub fn dispose(&self) {
        if self.state.disposed.replace(true) {
            return;
        }
        self.state.gestures.borrow_mut().clear();
        let mut commands = self.state.commands.borrow_mut();
        if matches!(commands.front(), Some(PlatformViewCommand::Create { .. })) {
            commands.clear();
        } else {
            commands.push_back(PlatformViewCommand::Dispose { id: self.state.id });
        }
    }

    /// Takes the commands queued since the last call, oldest first. The
    /// runtime collects them; hosts receive them from the runtime.
    #[must_use]
    pub fn take_commands(&self) -> Vec<PlatformViewCommand> {
        self.state.commands.borrow_mut().drain(..).collect()
    }

    fn queue(&self, command: PlatformViewCommand) {
        if !self.state.disposed.get() {
            self.state.commands.borrow_mut().push_back(command);
        }
    }
}

impl PartialEq for PlatformViewController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }
}

impl fmt::Debug for PlatformViewController {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlatformViewController")
            .field("id", &self.state.id)
            .field("view_type", &self.state.view_type)
            .field("disposed", &self.state.disposed.get())
            .finish_non_exhaustive()
    }
}

/// The [`MetaData`] payload that marks a platform view's area.
pub(crate) struct PlatformViewMarker(pub(crate) PlatformViewController);

/// Flutter's `PlatformViewSurface`: takes the biggest size its constraints
/// allow (`sizedByParent`, `constraints.biggest`), paints nothing, and
/// hit tests according to `hit_test_behavior`. The default platform contender
/// forwards contacts only after the gesture arena accepts them. Hover does not
/// take part in the arena.
#[derive(Clone, Debug, PartialEq)]
pub struct PlatformViewSurface {
    controller: PlatformViewController,
    hit_test_behavior: PlatformViewHitTestBehavior,
}

impl PlatformViewSurface {
    /// A surface for `controller`'s view.
    #[must_use]
    pub fn new(controller: PlatformViewController) -> Self {
        Self {
            controller,
            hit_test_behavior: PlatformViewHitTestBehavior::Opaque,
        }
    }

    /// Flutter `hitTestBehavior`.
    #[must_use]
    pub fn hit_test_behavior(mut self, behavior: PlatformViewHitTestBehavior) -> Self {
        self.hit_test_behavior = behavior;
        self
    }
}

fn local_sample(event: RawPointerEvent) -> PlatformViewPointerEvent {
    PlatformViewPointerEvent {
        pointer: event.pointer,
        kind: event.kind,
        phase: event.phase,
        local_position: event.local_position,
        buttons: event.buttons,
    }
}

fn buffer_contact(controller: &PlatformViewController) -> impl Fn(RawPointerEvent) + 'static {
    let controller = controller.clone();
    move |event| {
        if controller.is_disposed() {
            return;
        }
        let event = local_sample(event);
        let mut gestures = controller.state.gestures.borrow_mut();
        if event.phase == PointerPhase::Down {
            gestures.entry(event.pointer).or_default();
        }
        let Some(contact) = gestures.get_mut(&event.pointer) else {
            return;
        };
        let finishes = event.phase == PointerPhase::Cancel
            || (event.phase == PointerPhase::Up && event.buttons == 0);
        if contact.forwarded {
            if finishes {
                gestures.remove(&event.pointer);
            }
            drop(gestures);
            controller.dispatch_pointer_event(event);
        } else if event.phase == PointerPhase::Cancel {
            gestures.remove(&event.pointer);
        } else {
            contact.buffered.push(event);
            contact.finished = finishes;
        }
    }
}

// The listener retains the hit transform and records local samples; the
// passive recognizer owns only whether a contact may leave that buffer.
struct PlatformArenaRecognizer {
    controller: PlatformViewController,
}

impl GestureRecognizer for PlatformArenaRecognizer {
    fn observe(&mut self, _: PointerEvent) -> GestureDecision {
        GestureDecision::Pending
    }

    fn observe_raw(&mut self, event: RawPointerEvent) -> GestureDecision {
        if event.phase == PointerPhase::Up
            && event.buttons == 0
            && self
                .controller
                .state
                .gestures
                .borrow()
                .get(&event.pointer)
                .is_some_and(|contact| !contact.forwarded && contact.finished)
        {
            // Up candidates are resolved together, after recognizers that
            // cannot win withdraw from the arena.
            GestureDecision::Accept(GestureAction::ArenaAccepted {
                pointer: event.pointer,
            })
        } else {
            GestureDecision::Pending
        }
    }

    fn can_win_uncontested(&self, pointer: u64) -> bool {
        self.controller
            .state
            .gestures
            .borrow()
            .contains_key(&pointer)
    }

    fn dispatch(&mut self, action: GestureAction) {
        let GestureAction::ArenaAccepted { pointer } = action else {
            return;
        };
        let mut gestures = self.controller.state.gestures.borrow_mut();
        let Some(contact) = gestures.get_mut(&pointer) else {
            return;
        };
        contact.forwarded = true;
        let buffered = std::mem::take(&mut contact.buffered);
        if contact.finished {
            gestures.remove(&pointer);
        }
        drop(gestures);
        for event in buffered {
            self.controller.dispatch_pointer_event(event);
        }
    }

    fn reject_pointer(&mut self, pointer: u64) {
        self.controller.state.gestures.borrow_mut().remove(&pointer);
    }

    fn cancel_pointer(&mut self, pointer: u64) {
        self.reject_pointer(pointer);
    }

    fn dispose(&mut self) {
        self.controller.state.gestures.borrow_mut().clear();
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl From<PlatformViewSurface> for Widget {
    fn from(surface: PlatformViewSurface) -> Self {
        let controller = surface.controller;
        let area = SizedBox::new().width(f32::INFINITY).height(f32::INFINITY);
        let behavior = match surface.hit_test_behavior {
            PlatformViewHitTestBehavior::Opaque => HitTestBehavior::Opaque,
            PlatformViewHitTestBehavior::Translucent => HitTestBehavior::Translucent,
            // No listener: the area takes no pointers, so what is behind
            // it receives them.
            PlatformViewHitTestBehavior::Transparent => {
                return MetaData::new(PlatformViewMarker(controller))
                    .child(area)
                    .into();
            }
        };
        let listener = Listener::new(area)
            .behavior(behavior)
            .on_pointer_down(buffer_contact(&controller))
            .on_pointer_move(buffer_contact(&controller))
            .on_pointer_hover({
                let controller = controller.clone();
                move |event| controller.dispatch_pointer_event(local_sample(event))
            })
            .on_pointer_up(buffer_contact(&controller))
            .on_pointer_cancel(buffer_contact(&controller));
        let recognizer = GestureRecognizerFactoryWithHandlers::new(
            {
                let controller = controller.clone();
                move || PlatformArenaRecognizer {
                    controller: controller.clone(),
                }
            },
            {
                let controller = controller.clone();
                move |recognizer: &mut PlatformArenaRecognizer| {
                    if recognizer.controller != controller {
                        recognizer.dispose();
                        recognizer.controller = controller.clone();
                    }
                }
            },
        );
        let surface = RawGestureDetector::new(listener)
            .behavior(behavior)
            .exclude_from_semantics(true)
            .gesture(recognizer);
        MetaData::new(PlatformViewMarker(controller))
            .behavior(behavior)
            .child(surface)
            .into()
    }
}

/// Where a mounted platform view is after layout, in window coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct PlatformViewPlacement {
    /// The view.
    pub controller: PlatformViewController,
    /// The view's bounds.
    pub bounds: Rect,
    /// The part of `bounds` inside every ancestor's bounds, which is also
    /// where hit testing reaches it; `None` when nothing is left.
    pub visible_bounds: Option<Rect>,
}
