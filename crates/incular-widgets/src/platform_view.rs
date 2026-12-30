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
    any::TypeId,
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashSet, VecDeque},
    fmt,
    rc::{Rc, Weak},
};

use incular_config::TextDirection;
use incular_core::{PointerPhase, Rect, reactivity::DependencySource, time::Instant};
use incular_gestures::{
    ErasedGestureRecognizerFactory, FocusNode, GestureAction, GestureDecision, GestureRecognizer,
    GestureRecognizerFactoryWithHandlers, PointerEvent, RawPointerEvent,
};
use incular_platform::{
    PlatformOperationError, PlatformOperationErrorKind, PlatformViewCommand,
    PlatformViewFocusOperation, PlatformViewId, PlatformViewPointerEvent, next_platform_view_id,
};

use crate::{
    BuildContext, Directionality, Focus, HitTestBehavior, Listener, MetaData, RawGestureDetector,
    SizedBox, Widget,
};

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

type PlatformViewCreatedCallback = Rc<dyn Fn(PlatformViewId)>;

struct ControllerState {
    id: PlatformViewId,
    view_type: String,
    layout_direction: Cell<TextDirection>,
    disposed: Cell<bool>,
    created: Cell<bool>,
    creation_error: RefCell<Option<PlatformOperationError>>,
    create_without_layout: Cell<bool>,
    focus_protocol: Cell<PlatformFocusProtocol>,
    intercepts_native_touches: Cell<bool>,
    on_created: RefCell<Option<PlatformViewCreatedCallback>>,
    created_listeners: RefCell<BTreeMap<u64, PlatformViewCreatedCallback>>,
    next_created_listener: Cell<u64>,
    commands: RefCell<VecDeque<PlatformViewCommand>>,
    gestures: RefCell<BTreeMap<u64, PlatformPointer>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlatformFocusProtocol {
    Android,
    Darwin,
    Link,
}

#[derive(Default)]
struct PlatformPointer {
    buffered: Vec<PlatformViewPointerEvent>,
    down_embedder_id: u64,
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
        Self::with_id(
            next_platform_view_id(),
            view_type.into(),
            creation_params,
            layout_direction,
        )
    }

    fn with_id(
        id: PlatformViewId,
        view_type: String,
        creation_params: Vec<u8>,
        layout_direction: TextDirection,
    ) -> Self {
        let create = PlatformViewCommand::Create {
            id,
            view_type: view_type.clone(),
            creation_params,
            layout_direction,
            initial_layout: None,
        };
        Self {
            state: Rc::new(ControllerState {
                id,
                view_type,
                layout_direction: Cell::new(layout_direction),
                disposed: Cell::new(false),
                created: Cell::new(false),
                creation_error: RefCell::new(None),
                create_without_layout: Cell::new(false),
                focus_protocol: Cell::new(PlatformFocusProtocol::Android),
                intercepts_native_touches: Cell::new(false),
                on_created: RefCell::new(None),
                created_listeners: RefCell::new(BTreeMap::new()),
                next_created_listener: Cell::new(0),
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

    /// Whether the view still needs its first nonempty layout to issue Create.
    #[must_use]
    pub fn awaiting_creation(&self) -> bool {
        !self.is_disposed()
            && !self.is_created()
            && !self.has_creation_failed()
            && !self.state.create_without_layout.get()
            && matches!(
                self.state.commands.borrow().front(),
                Some(PlatformViewCommand::Create { .. })
            )
    }

    /// Starts creation without requiring a layout size, for an adapter
    /// that supports it. The mounted link issues the request only once.
    pub fn create_without_layout(&self) -> bool {
        self.awaiting_creation() && !self.state.create_without_layout.replace(true)
    }

    pub(crate) fn has_unissued_layoutless_create(&self) -> bool {
        self.state.create_without_layout.get()
            && matches!(
                self.state.commands.borrow().front(),
                Some(PlatformViewCommand::Create { .. })
            )
    }

    #[doc(hidden)]
    pub fn record_initial_layout(&self, bounds: Option<Rect>) {
        if self.state.create_without_layout.get() {
            return;
        }
        if let Some(PlatformViewCommand::Create { initial_layout, .. }) =
            self.state.commands.borrow_mut().front_mut()
        {
            *initial_layout = bounds;
        }
    }

    /// Whether the host has acknowledged creation and the view is live.
    #[must_use]
    pub fn is_created(&self) -> bool {
        !self.is_disposed() && self.state.created.get()
    }

    #[doc(hidden)]
    pub fn may_present_before_creation(&self) -> bool {
        self.state.focus_protocol.get() != PlatformFocusProtocol::Darwin
    }

    /// Framework error context for a widget-owned Darwin creation request.
    #[doc(hidden)]
    pub fn framework_creation_failure_context(&self) -> Option<&'static str> {
        (self.state.focus_protocol.get() == PlatformFocusProtocol::Darwin)
            .then_some("while creating a Darwin platform view")
    }

    /// The host error if this controller's creation was rejected.
    #[must_use]
    pub fn creation_error(&self) -> Option<PlatformOperationError> {
        self.state.creation_error.borrow().clone()
    }

    #[doc(hidden)]
    pub fn has_creation_failed(&self) -> bool {
        self.state.creation_error.borrow().is_some()
    }

    #[doc(hidden)]
    pub fn reject_creation(&self, error: PlatformOperationError) -> bool {
        if self.is_disposed() || self.is_created() || self.has_creation_failed() {
            return false;
        }
        let mut commands = self.state.commands.borrow_mut();
        if matches!(commands.front(), Some(PlatformViewCommand::Create { .. })) {
            return false;
        }
        *self.state.creation_error.borrow_mut() = Some(error);
        // Detach callbacks before they are dropped, so a captured value
        // can inspect the terminal controller without a RefCell borrow.
        let on_created = self.state.on_created.borrow_mut().take();
        let listeners = std::mem::take(&mut *self.state.created_listeners.borrow_mut());
        commands.clear();
        drop(commands);
        self.state.gestures.borrow_mut().clear();
        drop((on_created, listeners));
        true
    }

    /// Registers a one-shot creation listener. A created, rejected or disposed
    /// view cannot emit another acknowledgement. The returned ID can be
    /// used to remove a listener before delivery.
    pub fn add_on_platform_view_created_listener(
        &self,
        listener: impl Fn(PlatformViewId) + 'static,
    ) -> Option<u64> {
        if self.is_disposed() || self.is_created() || self.has_creation_failed() {
            return None;
        }
        let id = self.state.next_created_listener.get();
        self.state.next_created_listener.set(id.checked_add(1)?);
        self.state
            .created_listeners
            .borrow_mut()
            .insert(id, Rc::new(listener));
        Some(id)
    }

    pub fn remove_on_platform_view_created_listener(&self, listener: u64) -> bool {
        self.state
            .created_listeners
            .borrow_mut()
            .remove(&listener)
            .is_some()
    }

    #[doc(hidden)]
    pub fn acknowledge_creation(&self) {
        if self.is_disposed() || self.has_creation_failed() || self.state.created.replace(true) {
            return;
        }
        let on_created = self.state.on_created.borrow_mut().take();
        if let Some(callback) = on_created {
            callback(self.id());
        }
        loop {
            let listener = self.state.created_listeners.borrow_mut().pop_first();
            let Some((_, callback)) = listener else { break };
            callback(self.id());
        }
    }

    fn framework_focus_changed(&self, focused: bool) {
        if !self.is_created() {
            return;
        }
        if focused {
            self.queue(PlatformViewCommand::SetTextInputClient { id: self.id() });
        } else if self.state.focus_protocol.get() != PlatformFocusProtocol::Darwin {
            self.clear_focus();
        }
    }

    #[doc(hidden)]
    pub fn focus_error_context(
        &self,
        operation: PlatformViewFocusOperation,
        kind: PlatformOperationErrorKind,
    ) -> Option<&'static str> {
        let protocol = self.state.focus_protocol.get();
        if protocol == PlatformFocusProtocol::Android
            && kind == PlatformOperationErrorKind::Unsupported
        {
            // AndroidView ignores the equivalent MissingPluginException.
            return None;
        }
        Some(match operation {
            PlatformViewFocusOperation::ClearFocus => "while clearing the platform view focus",
            PlatformViewFocusOperation::SetTextInputClient
                if protocol == PlatformFocusProtocol::Link =>
            {
                "while handling framework focus changed on platform view"
            }
            PlatformViewFocusOperation::SetTextInputClient => {
                "while setting the platform view client"
            }
        })
    }

    /// Flutter `dispatchPointerEvent`: forwards a pointer event in the
    /// view's coordinates.
    pub fn dispatch_pointer_event(&self, event: PlatformViewPointerEvent) {
        self.queue(PlatformViewCommand::Pointer {
            id: self.state.id,
            event,
        });
    }

    pub(crate) fn intercepts_native_touches(&self) -> bool {
        self.state.intercepts_native_touches.get() && self.is_created()
    }

    pub(crate) fn reject_intercepted_darwin_touch(&self, embedder_id: u64) {
        debug_assert!(self.intercepts_native_touches());
        // The Darwin interceptor rejects its current gesture. Flutter's
        // global route can do this even for a down with no embedder ID.
        if embedder_id == 0 {
            self.queue(PlatformViewCommand::RejectCurrentDarwinGesture { id: self.id() });
        } else {
            self.reject_gesture(embedder_id);
        }
    }

    fn reset_gestures(&self) -> BTreeMap<u64, PlatformPointer> {
        let contacts = std::mem::take(&mut *self.state.gestures.borrow_mut());
        // A retired Darwin arena rejects its unresolved contacts, whether
        // the view is leaving the tree or the recognizer types changed.
        if self.intercepts_native_touches() {
            for contact in contacts.values().filter(|contact| !contact.forwarded) {
                self.reject_intercepted_darwin_touch(contact.down_embedder_id);
            }
        }
        contacts
    }

    /// Rejects a host gesture whose Down packet supplied a nonzero embedder
    /// identity. An unknown identity cannot address a native contact.
    pub fn reject_gesture(&self, embedder_id: u64) {
        if embedder_id != 0 {
            self.queue(PlatformViewCommand::RejectGesture {
                id: self.id(),
                embedder_id,
            });
        }
    }

    /// Flutter `setLayoutDirection`. An unissued view starts in the new
    /// direction; only an already issued view needs a separate message.
    pub fn set_layout_direction(&self, direction: TextDirection) {
        if self.state.layout_direction.replace(direction) == direction
            || self.is_disposed()
            || self.has_creation_failed()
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
    /// reaches the host. Returns `false`, and sends nothing, for a view that
    /// is already gone, where Flutter throws.
    pub fn dispose(&self) -> bool {
        if self.is_disposed() {
            return false;
        }
        drop(self.reset_gestures());
        self.state.disposed.set(true);
        self.state.on_created.borrow_mut().take();
        self.state.created_listeners.borrow_mut().clear();
        let mut commands = self.state.commands.borrow_mut();
        if self.has_creation_failed()
            || matches!(commands.front(), Some(PlatformViewCommand::Create { .. }))
        {
            commands.clear();
        } else {
            commands.push_back(PlatformViewCommand::Dispose { id: self.state.id });
        }
        true
    }

    /// Takes the commands queued since the last call, oldest first. The
    /// runtime collects them; hosts receive them from the runtime.
    #[must_use]
    pub fn take_commands(&self) -> Vec<PlatformViewCommand> {
        self.state.commands.borrow_mut().drain(..).collect()
    }

    fn queue(&self, command: PlatformViewCommand) {
        if !self.is_disposed() && !self.has_creation_failed() {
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
pub(crate) struct PlatformViewMarker {
    pub(crate) controller: PlatformViewController,
    pub(crate) focus_node: Option<FocusNode>,
    pub(crate) presentation: bool,
}

pub(crate) fn platform_view_marker(kind: &crate::WidgetKind) -> Option<&PlatformViewMarker> {
    let crate::WidgetKind::RawInput { kind, .. } = kind else {
        return None;
    };
    let crate::raw_input::RawInputKind::MetaData { data, .. } = kind.as_ref() else {
        return None;
    };
    data.downcast_ref()
}

/// Flutter's `PlatformViewSurface`: takes the biggest size its constraints
/// allow (`sizedByParent`, `constraints.biggest`), paints nothing, and
/// hit tests according to `hit_test_behavior`. The default platform contender
/// forwards contacts only after the gesture arena accepts them. Hover does not
/// take part in the arena.
#[derive(Clone)]
pub struct PlatformViewSurface {
    controller: PlatformViewController,
    hit_test_behavior: PlatformViewHitTestBehavior,
    focus_node: Option<FocusNode>,
    gesture_recognizers: Vec<ErasedGestureRecognizerFactory>,
}

impl fmt::Debug for PlatformViewSurface {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PlatformViewSurface")
            .field("controller", &self.controller)
            .field("hit_test_behavior", &self.hit_test_behavior)
            .field("focus_node", &self.focus_node)
            .field("gesture_recognizer_count", &self.gesture_recognizers.len())
            .finish()
    }
}

impl PartialEq for PlatformViewSurface {
    fn eq(&self, other: &Self) -> bool {
        self.controller == other.controller
            && self.hit_test_behavior == other.hit_test_behavior
            && self.focus_node == other.focus_node
            && self.gesture_recognizers.len() == other.gesture_recognizers.len()
            && self
                .gesture_recognizers
                .iter()
                .zip(&other.gesture_recognizers)
                .all(|(left, right)| left.ptr_eq(right))
    }
}

impl PlatformViewSurface {
    /// A surface for `controller`'s view.
    #[must_use]
    pub fn new(controller: PlatformViewController) -> Self {
        Self {
            controller,
            hit_test_behavior: PlatformViewHitTestBehavior::Opaque,
            focus_node: None,
            gesture_recognizers: Vec::new(),
        }
    }

    /// Attaches a focus node to bridge native focus and framework traversal
    /// as AndroidView does. A plain surface is not a focus boundary.
    #[must_use]
    pub fn focus_node(mut self, node: FocusNode) -> Self {
        self.focus_node = Some(node);
        self
    }

    /// Configures the embedded view's gesture arena team. These factories
    /// are optional: the default still wins when no other gesture claims
    /// the contact. A successful claim hands the stream to the controller
    /// rather than to the recognizer's winning callback.
    ///
    /// At most one factory is installed per recognizer type. Rebuilding
    /// with the same set of types retains the existing recognizers.
    #[must_use]
    pub fn gesture_recognizers<I, F>(mut self, factories: I) -> Self
    where
        I: IntoIterator<Item = F>,
        F: Into<ErasedGestureRecognizerFactory>,
    {
        let mut types = HashSet::new();
        self.gesture_recognizers = factories
            .into_iter()
            .map(Into::into)
            .filter(|factory| types.insert(factory.type_id()))
            .collect();
        self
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
        embedder_id: event.embedder_id,
    }
}

fn buffer_contact(controller: &PlatformViewController) -> impl Fn(RawPointerEvent) + 'static {
    let controller = controller.clone();
    move |event| {
        if controller.is_disposed() {
            return;
        }
        let down_embedder_id = event.embedder_id;
        let event = local_sample(event);
        let mut gestures = controller.state.gestures.borrow_mut();
        if event.phase == PointerPhase::Down {
            gestures
                .entry(event.pointer)
                .or_insert_with(|| PlatformPointer {
                    down_embedder_id,
                    ..PlatformPointer::default()
                });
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
    members: Vec<(TypeId, Box<dyn GestureRecognizer>)>,
}

impl PlatformArenaRecognizer {
    fn configure(
        &mut self,
        controller: &PlatformViewController,
        factories: &[ErasedGestureRecognizerFactory],
    ) {
        let same_types = self.members.len() == factories.len()
            && factories
                .iter()
                .all(|factory| self.members.iter().any(|(id, _)| *id == factory.type_id()));
        if self.controller != *controller || !same_types {
            for pointer in self.controller.reset_gestures().into_keys() {
                self.reject_members(pointer);
            }
            self.controller = controller.clone();
        }
        if !same_types {
            self.dispose_members();
            self.members = factories
                .iter()
                .filter_map(|factory| {
                    let mut member = factory.create();
                    if factory.initialize(member.as_mut()).is_err() {
                        member.dispose();
                        return None;
                    }
                    member.enable_platform_view_claims();
                    Some((factory.type_id(), member))
                })
                .collect();
        }
    }

    fn reject_members(&mut self, pointer: u64) {
        for (_, member) in &mut self.members {
            member.reject_pointer(pointer);
        }
    }

    fn dispose_members(&mut self) {
        for (_, mut member) in self.members.drain(..) {
            member.dispose();
        }
    }

    fn pending(&self, pointer: u64) -> bool {
        self.controller
            .state
            .gestures
            .borrow()
            .get(&pointer)
            .is_some_and(|contact| !contact.forwarded)
    }

    fn claim(pointer: u64) -> GestureDecision {
        GestureDecision::Accept(GestureAction::ArenaAccepted { pointer })
    }
}

impl GestureRecognizer for PlatformArenaRecognizer {
    fn observe(&mut self, _: PointerEvent) -> GestureDecision {
        GestureDecision::Pending
    }

    fn observe_raw(&mut self, event: RawPointerEvent) -> GestureDecision {
        let (pending, finished) = match self.controller.state.gestures.borrow().get(&event.pointer)
        {
            Some(contact) => (!contact.forwarded, contact.finished),
            None => return GestureDecision::Reject,
        };
        if !pending {
            return GestureDecision::Pending;
        }
        for (_, member) in &mut self.members {
            match member.observe_raw(event) {
                GestureDecision::Accept(_) => return Self::claim(event.pointer),
                GestureDecision::Reject | GestureDecision::Cancelled => {
                    member.reject_pointer(event.pointer);
                }
                GestureDecision::Pending => {}
            }
        }
        if finished {
            // Up candidates are resolved after recognizers that cannot win
            // have withdrawn. A child's rejection does not remove the captain.
            Self::claim(event.pointer)
        } else {
            GestureDecision::Pending
        }
    }

    fn raw_deadline(&self, pointer: u64) -> Option<Instant> {
        if !self.pending(pointer) {
            return None;
        }
        self.members
            .iter()
            .filter_map(|(_, member)| member.raw_deadline(pointer))
            .min()
    }

    fn poll_raw(&mut self, pointer: u64, now: Instant) -> GestureDecision {
        if self.pending(pointer) {
            for (_, member) in &mut self.members {
                if member
                    .raw_deadline(pointer)
                    .is_none_or(|deadline| deadline > now)
                {
                    continue;
                }
                match member.poll_raw(pointer, now) {
                    GestureDecision::Accept(_) => return Self::claim(pointer),
                    GestureDecision::Reject | GestureDecision::Cancelled => {
                        member.reject_pointer(pointer);
                    }
                    GestureDecision::Pending => {}
                }
            }
        }
        GestureDecision::Pending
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
        // The captain wins and siblings in its team lose even when one
        // of them was the reason the team won.
        self.reject_members(pointer);
        for event in buffered {
            self.controller.dispatch_pointer_event(event);
        }
    }

    fn reject_pointer(&mut self, pointer: u64) {
        let removed = self.controller.state.gestures.borrow_mut().remove(&pointer);
        self.reject_members(pointer);
        if let Some(contact) = removed.filter(|contact| !contact.forwarded) {
            if self.controller.intercepts_native_touches() {
                self.controller
                    .reject_intercepted_darwin_touch(contact.down_embedder_id);
            } else {
                self.controller.reject_gesture(contact.down_embedder_id);
            }
        }
    }

    fn cancel_pointer(&mut self, pointer: u64) {
        // The raw listener removes an actual host Cancel before arena
        // routing. A remaining contact was interrupted by the framework
        // instead (e.g. when the mounted gesture route disappears).
        let interrupted = self.controller.state.gestures.borrow_mut().remove(&pointer);
        self.reject_members(pointer);
        if let Some(contact) = interrupted.filter(|contact| !contact.forwarded)
            && self.controller.intercepts_native_touches()
        {
            self.controller
                .reject_intercepted_darwin_touch(contact.down_embedder_id);
        }
    }

    fn dispose(&mut self) {
        drop(self.controller.reset_gestures());
        self.dispose_members();
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl From<PlatformViewSurface> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(surface: PlatformViewSurface) -> Self {
        let controller = surface.controller;
        let focus_node = surface.focus_node;
        let marker = PlatformViewMarker {
            controller: controller.clone(),
            focus_node: focus_node.clone(),
            presentation: true,
        };
        let wrap_surface = |child: Widget| {
            // Keep this exact boundary stable when the native host later
            // attaches its own accessibility subtree to it.
            let mut semantics =
                crate::ExplicitSemantics::new(incular_semantics::Role::GenericContainer);
            semantics.state.container = true;
            let child = child.semantics(semantics);
            match focus_node {
                Some(node) => Focus::new(child)
                    .node(node)
                    .on_focus_change({
                        let controller = controller.clone();
                        move |focused| controller.framework_focus_changed(focused)
                    })
                    .into(),
                None => child,
            }
        };
        let area = SizedBox::new().width(f32::INFINITY).height(f32::INFINITY);
        let behavior = match surface.hit_test_behavior {
            PlatformViewHitTestBehavior::Opaque => HitTestBehavior::Opaque,
            PlatformViewHitTestBehavior::Translucent => HitTestBehavior::Translucent,
            // No listener: the area takes no pointers, so what is behind
            // it receives them.
            PlatformViewHitTestBehavior::Transparent => {
                return wrap_surface(MetaData::new(marker).child(area).into());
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
                    members: Vec::new(),
                }
            },
            {
                let controller = controller.clone();
                let factories = surface.gesture_recognizers;
                move |recognizer: &mut PlatformArenaRecognizer| {
                    recognizer.configure(&controller, &factories);
                }
            },
        );
        let surface = RawGestureDetector::new(listener)
            .behavior(behavior)
            .exclude_from_semantics(true)
            .gesture(recognizer);
        wrap_surface(
            MetaData::new(marker)
                .behavior(behavior)
                .child(surface)
                .into(),
        )
    }
}

#[derive(Clone)]
struct OwnedPlatformView {
    view_type: String,
    creation_params: Vec<u8>,
    layout_direction: Option<TextDirection>,
    hit_test_behavior: PlatformViewHitTestBehavior,
    gesture_recognizers: Vec<ErasedGestureRecognizerFactory>,
    on_platform_view_created: Option<PlatformViewCreatedCallback>,
}

impl OwnedPlatformView {
    /// Creates a declaration for the host's registered view type. A mounted
    /// declaration uses ambient Directionality unless overridden explicitly.
    #[must_use]
    fn new(view_type: impl Into<String>) -> Self {
        Self {
            view_type: view_type.into(),
            creation_params: Vec::new(),
            layout_direction: None,
            hit_test_behavior: PlatformViewHitTestBehavior::Opaque,
            gesture_recognizers: Vec::new(),
            on_platform_view_created: None,
        }
    }
}

// Distinct mount types keep a platform-widget replacement from accidentally
// inheriting the old view's controller and focus node.
const ANDROID_VIEW: u8 = 0;
const UIKIT_VIEW: u8 = 1;
const APPKIT_VIEW: u8 = 2;

struct OwnedPlatformViewMount<const KIND: u8> {
    controller: RefCell<Option<PlatformViewController>>,
    focus: RefCell<Option<FocusNode>>,
    creation_changed: Option<DependencySource>,
}

impl<const KIND: u8> crate::tree::RetainedState for OwnedPlatformViewMount<KIND> {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        if let Some(controller) = self.controller.borrow_mut().take() {
            controller.dispose();
        }
        if let Some(focus) = self.focus.take() {
            focus.dispose();
        }
    }

    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

impl OwnedPlatformView {
    fn into_widget<const KIND: u8>(self) -> Widget {
        let value = self;
        Widget::mount_scoped_builder(
            |_| OwnedPlatformViewMount::<KIND> {
                controller: RefCell::new(None),
                focus: RefCell::new(None),
                creation_changed: (KIND != ANDROID_VIEW).then(DependencySource::default),
            },
            move |mounted, context| {
                let direction = value
                    .layout_direction
                    .unwrap_or_else(|| Directionality::of(context));
                let mut active = mounted.controller.borrow_mut();
                if active
                    .as_ref()
                    .is_some_and(|old| old.view_type() != value.view_type)
                {
                    if let Some(old) = active.take() {
                        old.dispose();
                    }
                    if KIND != ANDROID_VIEW
                        && let Some(focus) = mounted.focus.take()
                    {
                        focus.dispose();
                    }
                }
                let controller = active.get_or_insert_with(|| {
                    let controller = PlatformViewController::new(
                        value.view_type.clone(),
                        value.creation_params.clone(),
                        direction,
                    );
                    controller
                        .state
                        .intercepts_native_touches
                        .set(KIND != ANDROID_VIEW);
                    let on_created = value.on_platform_view_created.clone();
                    if let Some(changed) = mounted.creation_changed.clone() {
                        controller
                            .state
                            .focus_protocol
                            .set(PlatformFocusProtocol::Darwin);
                        controller.create_without_layout();
                        *controller.state.on_created.borrow_mut() = Some(Rc::new(move |id| {
                            changed.notify();
                            if let Some(on_created) = &on_created {
                                on_created(id);
                            }
                        }));
                    } else {
                        *controller.state.on_created.borrow_mut() = on_created;
                    }
                    controller
                });
                controller.set_layout_direction(direction);
                if let Some(changed) = &mounted.creation_changed {
                    changed.track();
                    if !controller.is_created() {
                        return MetaData::new(PlatformViewMarker {
                            controller: controller.clone(),
                            focus_node: None,
                            presentation: false,
                        })
                        .child(SizedBox::expand())
                        .into();
                    }
                }
                let focus = mounted
                    .focus
                    .borrow_mut()
                    .get_or_insert_with(FocusNode::new)
                    .clone();
                PlatformViewSurface::new(controller.clone())
                    .focus_node(focus)
                    .hit_test_behavior(value.hit_test_behavior)
                    .gesture_recognizers(value.gesture_recognizers.iter().cloned())
                    .into()
            },
        )
    }
}

macro_rules! owned_platform_widget {
    ($(#[$meta:meta])* $name:ident, $kind:ident) => {
        $(#[$meta])*
        #[derive(Clone)]
        pub struct $name(OwnedPlatformView);

        impl $name {
            /// Creates a declaration for the host's registered view type.
            #[must_use]
            pub fn new(view_type: impl Into<String>) -> Self {
                Self(OwnedPlatformView::new(view_type))
            }

            /// Supplies the encoded bytes expected by the view's factory.
            #[must_use]
            pub fn creation_params(mut self, encoded: impl Into<Vec<u8>>) -> Self {
                self.0.creation_params = encoded.into();
                self
            }

            /// Overrides the layout direction inherited from the widget tree.
            #[must_use]
            pub fn layout_direction(mut self, direction: TextDirection) -> Self {
                self.0.layout_direction = Some(direction);
                self
            }

            #[must_use]
            pub fn hit_test_behavior(mut self, behavior: PlatformViewHitTestBehavior) -> Self {
                self.0.hit_test_behavior = behavior;
                self
            }

            #[must_use]
            pub fn gesture_recognizers<I, F>(mut self, factories: I) -> Self
            where
                I: IntoIterator<Item = F>,
                F: Into<ErasedGestureRecognizerFactory>,
            {
                self.0.gesture_recognizers = factories.into_iter().map(Into::into).collect();
                self
            }

            /// Called once for this view ID, after the host confirms creation.
            #[must_use]
            pub fn on_platform_view_created(
                mut self,
                callback: impl Fn(PlatformViewId) + 'static,
            ) -> Self {
                self.0.on_platform_view_created = Some(Rc::new(callback));
                self
            }
        }

        impl From<$name> for Widget {
            #[cfg_attr(debug_assertions, track_caller)]
            fn from(value: $name) -> Self {
                value.0.into_widget::<$kind>()
            }
        }
    };
}

owned_platform_widget!(
    /// Owns an Android platform view. Creation waits for nonempty layout.
    /// Hosts without an adapter leave the reserved area empty.
    AndroidView,
    ANDROID_VIEW
);

owned_platform_widget!(
    /// Owns a UIKit view. The host can create it before layout, and the
    /// widget owns the focus node for its mounted lifetime.
    UiKitView,
    UIKIT_VIEW
);

owned_platform_widget!(
    /// Owns an AppKit view, including its pre-layout creation and retained
    /// focus node. A host adapter displays the native view.
    AppKitView,
    APPKIT_VIEW
);

/// A linked platform view can claim its reserved ID only once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PlatformViewIdClaimError {
    /// The link has already retired this reservation.
    #[error("platform view reservation {0:?} is no longer live")]
    Retired(PlatformViewId),
    /// A cloned factory parameter changed its public ID.
    #[error("platform view ID {actual:?} does not match reservation {expected:?}")]
    WrongId {
        /// The ID originally reserved by the link.
        expected: PlatformViewId,
        /// The supplied ID.
        actual: PlatformViewId,
    },
    /// Another controller already owns this reservation.
    #[error("platform view reservation {0:?} already owns a controller")]
    AlreadyClaimed(PlatformViewId),
}

/// The reserved identity and lifecycle callbacks supplied to a
/// [`PlatformViewLink`] controller factory.
#[derive(Clone)]
pub struct PlatformViewCreationParams {
    /// Stable host ID for this controller.
    pub id: PlatformViewId,
    /// Host registration key for the requested view.
    pub view_type: String,
    connection: Rc<PlatformViewLinkConnection>,
}

impl PlatformViewCreationParams {
    /// Creates the controller with the ID reserved by the link. By default
    /// its Create command waits for a nonempty layout.
    ///
    /// Panics if the reservation is invalid, already claimed, or retired.
    /// Use [Self::try_create_controller] to handle that error explicitly.
    #[must_use]
    pub fn create_controller(
        &self,
        creation_params: impl Into<Vec<u8>>,
        layout_direction: TextDirection,
    ) -> PlatformViewController {
        self.try_create_controller(creation_params, layout_direction)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// Claims this link's reservation without creating a second controller
    /// or sending a host request when the ID is already in use.
    pub fn try_create_controller(
        &self,
        creation_params: impl Into<Vec<u8>>,
        layout_direction: TextDirection,
    ) -> Result<PlatformViewController, PlatformViewIdClaimError> {
        let creation_params = creation_params.into();
        let id = self.connection.reserved_id;
        if self.id != id {
            return Err(PlatformViewIdClaimError::WrongId {
                expected: id,
                actual: self.id,
            });
        }
        if !self.connection.live.get() {
            return Err(PlatformViewIdClaimError::Retired(id));
        }
        if self.connection.claimed.replace(true) {
            return Err(PlatformViewIdClaimError::AlreadyClaimed(id));
        }
        Ok(PlatformViewController::with_id(
            id,
            self.view_type.clone(),
            creation_params,
            layout_direction,
        ))
    }

    /// Confirms creation when the factory manages acknowledgements itself.
    /// Normally the host sends a `PlatformViewHostEvent::Created` instead.
    pub fn on_platform_view_created(&self, id: PlatformViewId) {
        if self.id == id && self.connection.reserved_id == id && self.connection.live.get() {
            if let Some(state) = self.connection.controller.borrow().upgrade() {
                PlatformViewController { state }.acknowledge_creation();
            } else {
                // A factory can confirm synchronously before returning its
                // controller. The link will attach that controller below.
                self.connection.mark_ready();
            }
        }
    }

    /// Transfers native focus into the framework. A native notification
    /// that focus was lost does not override the next framework target.
    pub fn on_focus_changed(&self, focused: bool) {
        if !focused || self.id != self.connection.reserved_id || !self.connection.live.get() {
            return;
        }
        let controller = self.connection.controller.borrow().upgrade();
        if !controller.is_some_and(|state| PlatformViewController { state }.has_creation_failed()) {
            self.connection.focus.request_focus();
        }
    }
}

type CreateLinkedView = dyn Fn(PlatformViewCreationParams) -> PlatformViewController;
type BuildLinkedSurface = dyn for<'a> Fn(&BuildContext<'a>, PlatformViewController) -> Widget;

/// Connects a retained framework surface to one host view. While creation
/// is pending it reserves layout without exposing pointer handling.
/// Like Flutter, it retains the first readiness transition: later type
/// replacements rebuild the surface without waiting for another one.
#[derive(Clone)]
pub struct PlatformViewLink {
    view_type: String,
    create: Rc<CreateLinkedView>,
    surface: Rc<BuildLinkedSurface>,
}

impl PlatformViewLink {
    #[must_use]
    pub fn new(
        view_type: impl Into<String>,
        on_create_platform_view: impl Fn(PlatformViewCreationParams) -> PlatformViewController + 'static,
        surface_factory: impl for<'a> Fn(&BuildContext<'a>, PlatformViewController) -> Widget + 'static,
    ) -> Self {
        Self {
            view_type: view_type.into(),
            create: Rc::new(on_create_platform_view),
            surface: Rc::new(surface_factory),
        }
    }
}

struct PlatformViewLinkConnection {
    reserved_id: PlatformViewId,
    claimed: Cell<bool>,
    live: Cell<bool>,
    ready: Cell<bool>,
    controller: RefCell<Weak<ControllerState>>,
    focus: FocusNode,
    changed: DependencySource,
}

impl PlatformViewLinkConnection {
    fn mark_ready(&self) {
        if self.live.get() && !self.ready.replace(true) {
            self.changed.notify();
        }
    }
}

/// Until the controller and its listeners are installed, the factory can
/// still unwind. Escaped clones of its params must then become inert.
struct UnpublishedLinkReservation<'a> {
    live: &'a Cell<bool>,
    published: bool,
}

impl Drop for UnpublishedLinkReservation<'_> {
    fn drop(&mut self) {
        if !self.published {
            self.live.set(false);
        }
    }
}

struct LinkedPlatformView {
    view_type: String,
    controller: PlatformViewController,
    connection: Rc<PlatformViewLinkConnection>,
    surface: Option<Widget>,
}

impl Drop for LinkedPlatformView {
    fn drop(&mut self) {
        self.connection.live.set(false);
        self.controller.dispose();
    }
}

struct PlatformViewLinkMount {
    focus: FocusNode,
    first_view_created: Cell<bool>,
    active: RefCell<Option<LinkedPlatformView>>,
}

impl crate::tree::RetainedState for PlatformViewLinkMount {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn dispose(&self) {
        self.active.borrow_mut().take();
    }

    fn rebind_revision(&self, _: Rc<Cell<u64>>) {}
}

impl From<PlatformViewLink> for Widget {
    #[cfg_attr(debug_assertions, track_caller)]
    fn from(link: PlatformViewLink) -> Self {
        Widget::mount_scoped_builder(
            |_| PlatformViewLinkMount {
                focus: FocusNode::new(),
                first_view_created: Cell::new(false),
                active: RefCell::new(None),
            },
            move |mount, context| {
                let mut active = mount.active.borrow_mut();
                if active
                    .as_ref()
                    .is_some_and(|view| view.view_type != link.view_type)
                {
                    active.take();
                }
                let view = active.get_or_insert_with(|| {
                    let id = next_platform_view_id();
                    let connection = Rc::new(PlatformViewLinkConnection {
                        reserved_id: id,
                        claimed: Cell::new(false),
                        live: Cell::new(true),
                        ready: Cell::new(false),
                        controller: RefCell::new(Weak::new()),
                        focus: mount.focus.clone(),
                        changed: DependencySource::default(),
                    });
                    let mut reservation = UnpublishedLinkReservation {
                        live: &connection.live,
                        published: false,
                    };
                    let params = PlatformViewCreationParams {
                        id,
                        view_type: link.view_type.clone(),
                        connection: connection.clone(),
                    };
                    let controller = (link.create)(params);
                    assert_eq!(
                        controller.id(),
                        id,
                        "PlatformViewLink controller must use its reserved ID"
                    );
                    controller
                        .state
                        .focus_protocol
                        .set(PlatformFocusProtocol::Link);
                    *connection.controller.borrow_mut() = Rc::downgrade(&controller.state);
                    if connection.ready.get() {
                        controller.acknowledge_creation();
                    } else {
                        let weak = Rc::downgrade(&connection);
                        *controller.state.on_created.borrow_mut() = Some(Rc::new(move |_| {
                            if let Some(connection) = weak.upgrade() {
                                connection.mark_ready();
                            }
                        }));
                    }
                    reservation.published = true;
                    drop(reservation);
                    LinkedPlatformView {
                        view_type: link.view_type.clone(),
                        controller,
                        connection,
                        surface: None,
                    }
                });
                view.connection.changed.track();
                if view.connection.ready.get() {
                    mount.first_view_created.set(true);
                }
                if !mount.first_view_created.get() {
                    // The placeholder sizes the creation request, but does
                    // not participate in native semantic or pointer routing.
                    return MetaData::new(PlatformViewMarker {
                        controller: view.controller.clone(),
                        focus_node: None,
                        presentation: false,
                    })
                    .child(SizedBox::expand())
                    .into();
                }
                let surface = view
                    .surface
                    .get_or_insert_with(|| (link.surface)(context, view.controller.clone()))
                    .clone();
                let controller = view.controller.clone();
                let marker = MetaData::new(PlatformViewMarker {
                    controller: controller.clone(),
                    focus_node: Some(mount.focus.clone()),
                    presentation: false,
                })
                .child(surface);
                Focus::new(marker)
                    .node(mount.focus.clone())
                    .on_focus_change(move |focused| {
                        if !focused {
                            controller.clear_focus();
                        }
                        // PlatformViewLink keeps the native client selected
                        // even when it asks that client to clear focus.
                        controller.queue(PlatformViewCommand::SetTextInputClient {
                            id: controller.id(),
                        });
                    })
                    .into()
            },
        )
    }
}

/// Where a mounted platform view is after layout, in window coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct PlatformViewPlacement {
    /// The view.
    pub controller: PlatformViewController,
    /// The mounted framework focus boundary, if enabled for this surface.
    pub focus_node: Option<FocusNode>,
    /// The window-space origin and untransformed local size. An explicitly
    /// layoutless request can appear before useful layout exists.
    pub initial_layout: Option<Rect>,
    /// The view's transformed bounds after layout.
    pub bounds: Rect,
    /// The part of `bounds` inside every ancestor's bounds, which is also
    /// where hit testing reaches it; `None` when nothing is left.
    pub visible_bounds: Option<Rect>,
}
