use crate::FlutterEngineKeyEvent;
use crate::application_types::{
    ApplicationLifecycle, LifecycleTransition, RuntimeErrorReport, WindowError,
};
#[cfg(feature = "devtools")]
use crate::environment::DEV_TASK_COMPLETION;
#[cfg(feature = "devtools")]
use crate::environment::ReactiveRootId;
use crate::environment::{
    BuildScope, BuildScopeGuard, EnvironmentFields, InitialBuildDependencies, ReactiveQueue,
    environment_change_mask, install_focus_scope_watch,
};
use crate::focus_keys::{FocusKeyHandlers, FocusKeySubscription};
use crate::profiling;
use crate::profiling::FrameTimings;
use crate::reactive::ReactiveBinding;
use crate::tasks::MaybeSend;
#[cfg(not(target_arch = "wasm32"))]
use crate::tasks::TokioHandle;
use crate::tasks::{
    self, RuntimeDiagnostics, RuntimeSpawner, RuntimeWake, Task, TaskFailure, TaskHandle,
    TaskScope, UiDispatcher,
};
use crate::text_shortcuts::{TextIntent, TextShortcutPlatform};
use crate::undo::{UndoGroups, UndoHistoryController, UndoHistoryState};
use crate::window_commands::{WindowHandle, WindowOpener};
use crate::window_state::WindowManager;
use incular_config::{Constraints, RuntimeEnvironment, TargetPlatform, ViewConfiguration};
use incular_core::fast_hash::{FastHashMap, FastHashSet, remove_rare};
use incular_core::time::Instant;
use incular_core::{
    Code, HardwareKeyOrigin, ImeEvent, InputEvent, KeyboardEvent, Offset, PRIMARY_POINTER_BUTTON,
    PointerPhase, PointerSampleMetadata, Rect, Size,
};
use incular_core::{IdGenerator, ValueNotifier};
use incular_platform::{
    AppLifecycleBinding, AppLifecycleError, AppLifecycleState, AppLifecycleStateChange,
    BackGestureEvent, Clipboard, ClipboardCapabilities, ClipboardError, ClipboardWriteReport,
    DataTransfer, ExternalDragEvent, ExternalDragResponse, HoverDeviceChange, HoverDeviceEvent,
    KeyboardInputSource, MemoryClipboard, PlatformEvent, PlatformLifecycle, PlatformViewCommand,
    PlatformViewCreationError, PlatformViewFocusError, PlatformViewHostEvent, PlatformViewId,
    SystemUiOverlayStyle, TextInputAction, TextInputClientId, TextInputCommand,
    TextInputConfiguration, TextInputState, TextInputType, TransferReadRequest, UndoDirection,
    UndoManagerCommand, WindowId, WindowLifecycle, WindowMetrics, WindowOperation, WindowOptions,
};
use incular_rendering::DisplayList;
use incular_semantics::{SemanticAction, SemanticNodeId};
#[cfg(feature = "devtools")]
use incular_widgets::internal::InvalidationCause;
use incular_widgets::internal::{
    ActionId, ButtonInk, ConvertedPointerEvent, ConvertedPointerKind, Diagnostics,
    DirectionalFocusResolution, ElementId, MouseCursor, PlatformMenuBinding, PointerData,
    PointerDeviceKind, PointerEventConverter, PointerHitTest, PointerRouter, RawPointerEvent,
    SequentialFocusResolution, TextEditingController, TextRange, TextSelection, TreeError,
    WidgetTree, WindowInteraction,
};
use incular_widgets::{
    FocusHighlightManager, FocusHighlightMode, FocusNode, KeyEventResult, TextInputActionHint,
    Widget,
};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::{Rc, Weak},
    time::Duration,
};

enum PendingProcessText {
    Region(ElementId),
    Editor {
        field: ElementId,
        controller_id: u64,
        revision: u64,
        presentation: u64,
        read_only: bool,
    },
}

mod hover_devices;
pub use hover_devices::MouseCursorUpdate;
mod floating_cursor;
mod system_chrome;
mod text_actions;
pub use text_actions::{EditorClipboardError, EditorClipboardOperation};
mod autofill;
mod handwriting;
mod text_gestures;

struct AndroidStylusHandwritingHost {
    is_available: Box<dyn Fn() -> bool>,
    start: Box<dyn Fn()>,
}
mod navigation_pointer;
mod predictive_navigation;
mod touch_resampling;
use navigation_pointer::NavigationPointerState;
pub(crate) use predictive_navigation::BackAttempt;

/// Sequence numbering runtime driver domains so outlet ownership errors
/// can name the runtimes involved.
static RUNTIME_SEQUENCE: IdGenerator = IdGenerator::new();

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameStats {
    pub updated_elements: usize,
    pub rebuilt_elements: u64,
    pub laid_out_render_objects: u64,
    pub repainted_render_objects: u64,
    pub composited: u64,
    pub active_animations: u64,
    pub display_list_commands: usize,
    pub requested_another_frame: bool,
    /// Monotonic per-phase CPU durations. Phases never nest.
    pub timings: FrameTimings,
}
/// Logical layout and physical presentation size of a configured view frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewFrameGeometry {
    pub logical_size: Size,
    pub physical_size: Option<Size>,
    /// True when the view's own size was read from retained content.
    pub used_child_size: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventTarget {
    pub element: ElementId,
    pub action: Option<ActionId>,
}
/// A host-level handler rejected one converted event before its delivery.
/// The event is removed, while the rest of the packet can be resumed.
#[derive(Debug, thiserror::Error)]
#[error("{cause} while handling a pointer data packet: {event:?}")]
pub struct PointerPacketDispatchError<E> {
    pub cause: E,
    pub event: ConvertedPointerEvent,
}

type PacketContactKey = (u64, u64);
type FocusDebugSink = Rc<dyn Fn(&str)>;
type DebugListener = Box<dyn Fn(&str)>;
type CaretRevealKey = (ElementId, u64, TextSelection);
type ErrorObservers<E> = Vec<Rc<dyn Fn(&E)>>;
type SemanticsEventHandler =
    Rc<dyn Fn(Option<incular_semantics::SemanticNodeId>, incular_platform::SemanticsEvent)>;
type PendingPacketCancels = RefCell<Vec<PacketContactKey>>;
type EditorSelectionSnapshot = (
    Option<TextSelection>,
    incular_text::TextAffinity,
    bool,
    Option<(usize, usize)>,
);

#[expect(
    clippy::large_enum_variant,
    reason = "queued only during warm-up builds; boxing would allocate per held event"
)]
enum WarmUpPacketInput {
    Event(ConvertedPointerEvent),
    Cancel(PacketContactKey),
}

/// A view-scoped handle for canceling a physical packet contact from an input
/// callback. Cancellation is queued rather than dispatching recursively.
#[derive(Clone)]
pub struct PointerPacketCancellation {
    queue: Weak<PendingPacketCancels>,
}

impl PointerPacketCancellation {
    /// Queue a cancel ahead of the next packet event. Returns false if the
    /// owning view has been dropped.
    pub fn cancel(&self, device: u64, pointer: u64) -> bool {
        let Some(queue) = self.queue.upgrade() else {
            return false;
        };
        queue.borrow_mut().push((device, pointer));
        true
    }
}

/// Debug-facing focus state without exposing native event-loop details.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FocusDiagnostics {
    pub focused_element: Option<ElementId>,
    pub text_pointer_capture: Option<ElementId>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditingDiagnostics {
    pub key_down_received: u64,
    pub key_up_received: u64,
    pub backspace_commands: u64,
    pub delete_commands: u64,
    pub text_commits: u64,
    pub ime_events: u64,
    /// Native client syncs that fell back to comparing the editing value.
    pub ime_value_comparisons: u64,
}

/// Open IME composition. Native IME events carry no session identity,
/// so the field and controller that received the latest Preedit are
/// the only routing authority for the matching Commit/End. The
/// controller handle is retained so cleanup always addresses the
/// composition's own editor, never the currently focused one.
///
/// Preedit → update → Commit → End: Commit retires the owner; End is ignored.
/// Preedit → End: cancellation; the owner's preedit clears, no text changes.
/// Preedit → focus moves: focus change cancels first; later events start fresh.
/// Preedit → controller replaced, field unmounted, or field no longer
///   editable: the owner stops validating and is cancelled, never committed.
/// Commit without Preedit: ownerless, applies to the focused field directly.
struct ImeCompositionOwner {
    field: ElementId,
    controller: TextEditingController,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum InitialFocus {
    AwaitingLayout,
    Settled,
}

/// Stops actually visited along the active directional run.
struct DirectionalFocusHistory {
    direction: Code,
    stops: Vec<(ElementId, Option<FocusNode>)>,
}

fn reverses_focus_direction(first: Code, next: Code) -> bool {
    matches!(
        (first, next),
        (Code::ArrowUp, Code::ArrowDown)
            | (Code::ArrowDown, Code::ArrowUp)
            | (Code::ArrowLeft, Code::ArrowRight)
            | (Code::ArrowRight, Code::ArrowLeft)
    )
}

/// Focus parked at the app root on desktop/web while inactive.
struct ParkedFocus {
    target: ElementId,
    node: Option<FocusNode>,
}

#[derive(Clone, Copy)]
struct MountedTextInputConnection {
    client: TextInputClientId,
    target: ElementId,
}

/// One platform key message entering focus routing. Raw-only messages
/// create a typed event from their portable fields. Combined messages
/// deliver their two views together and update hardware state only once.
#[derive(Clone, Debug)]
pub enum KeyMessage {
    Typed(KeyboardEvent),
    Raw(incular_widgets::RawKeyEvent),
    TypedAndRaw {
        typed: KeyboardEvent,
        raw: incular_widgets::RawKeyEvent,
    },
    /// Optional Flutter engine ingress with ordered typed packets and the
    /// original raw payload, which is never duplicated per typed packet.
    FlutterBatch {
        typed: Vec<FlutterEngineKeyEvent>,
        raw: Option<incular_widgets::RawKeyEvent>,
    },
}

#[derive(Clone, Copy)]
enum KeyMessageSource<'a> {
    Typed,
    Raw(&'a incular_widgets::RawKeyEvent),
    Paired(&'a incular_widgets::RawKeyEvent),
    FlutterBatch {
        before: &'a [FlutterEngineKeyEvent],
        raw: Option<&'a incular_widgets::RawKeyEvent>,
        last_synthesized: bool,
    },
    Portable,
}

impl<'a> KeyMessageSource<'a> {
    fn raw_delivery(self) -> incular_widgets::RawKeyDelivery<'a> {
        use incular_widgets::RawKeyDelivery;
        match self {
            Self::Typed => RawKeyDelivery::Absent,
            Self::Raw(raw) | Self::Paired(raw) => RawKeyDelivery::Supplied(raw),
            Self::FlutterBatch { raw, .. } => {
                raw.map_or(RawKeyDelivery::Absent, RawKeyDelivery::Supplied)
            }
            Self::Portable => RawKeyDelivery::Mirror,
        }
    }

    fn into_message(self, event: KeyboardEvent) -> KeyMessage {
        match self {
            Self::Typed => KeyMessage::Typed(event),
            Self::Raw(raw) => KeyMessage::Raw(raw.clone()),
            Self::Paired(raw) => KeyMessage::TypedAndRaw {
                typed: event,
                raw: raw.clone(),
            },
            Self::FlutterBatch {
                before,
                raw,
                last_synthesized,
            } => {
                let mut typed = before.to_vec();
                typed.push(FlutterEngineKeyEvent::new(event, last_synthesized));
                KeyMessage::FlutterBatch {
                    typed,
                    raw: raw.cloned(),
                }
            }
            Self::Portable => KeyMessage::TypedAndRaw {
                raw: event.clone().into(),
                typed: event,
            },
        }
    }
}

/// A caught key-message callback failure. Hardware pressed state has
/// already been updated for this message.
pub struct KeyMessageHandlerError {
    pub message: KeyMessage,
    pub payload: Box<dyn Any + Send + 'static>,
}

#[derive(Default)]
enum KeyMessageRoute {
    #[default]
    Focus,
    Disabled,
    Custom(Box<dyn Fn(&KeyMessage) -> bool>),
}

/// A caught failure from a window-wide hardware-key handler. The event
/// is the same portable event whose pressed state the runtime recorded.
pub struct HardwareKeyHandlerError {
    pub event: KeyboardEvent,
    pub payload: Box<dyn Any + Send + 'static>,
}

/// A field that hides its text asks for a password keyboard.
fn keyboard_input_type(field: &incular_widgets::TextFieldInputSnapshot) -> TextInputType {
    if field.obscure_text && field.input_type == TextInputType::Text {
        TextInputType::Password
    } else {
        field.input_type
    }
}

fn resolve_text_input_action(
    hint: TextInputActionHint,
    input_type: TextInputType,
) -> TextInputAction {
    match hint {
        TextInputActionHint::Automatic if input_type == TextInputType::Multiline => {
            TextInputAction::Newline
        }
        TextInputActionHint::Automatic | TextInputActionHint::Done => TextInputAction::Done,
        TextInputActionHint::Unspecified => TextInputAction::Unspecified,
        TextInputActionHint::None => TextInputAction::None,
        TextInputActionHint::Go => TextInputAction::Go,
        TextInputActionHint::Search => TextInputAction::Search,
        TextInputActionHint::Send => TextInputAction::Send,
        TextInputActionHint::Next => TextInputAction::Next,
        TextInputActionHint::Previous => TextInputAction::Previous,
        TextInputActionHint::Newline => TextInputAction::Newline,
        TextInputActionHint::ContinueAction => TextInputAction::ContinueAction,
        TextInputActionHint::Join => TextInputAction::Join,
        TextInputActionHint::Route => TextInputAction::Route,
        TextInputActionHint::EmergencyCall => TextInputAction::EmergencyCall,
    }
}

type LiveTextStart =
    dyn Fn(
        TextInputClientId,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>>>>;

pub(crate) type PendingPlatformMenuIntents =
    Rc<RefCell<VecDeque<(Option<WindowId>, incular_widgets::internal::ErasedIntent)>>>;

/// Retained application execution, input dispatch and frame coordination.
pub struct Runtime {
    pub(crate) tree: WidgetTree,
    pending_platform_menu_intents: PendingPlatformMenuIntents,
    system_sound: incular_platform::SystemSound,
    /// Input-dispatch time accumulated since the last frame consumed it.
    pub(crate) pending_event_processing_us: u32,
    /// The time stamped on input events, when a test drives the clock
    /// (Flutter's `TestPointer` time stamps); the wall clock otherwise.
    input_clock: Option<Instant>,
    /// The host's number for the pointer sample being handled.
    input_embedder_id: u64,
    /// The focused cursor can arm a timer without keeping the frame loop hot.
    cursor_blink_deadline: Option<Instant>,
    scrollbar_fade_deadline: Option<Instant>,
    floating_caret: Option<floating_cursor::FloatingCaretRun>,
    debug_deterministic_cursor: bool,
    #[cfg(debug_assertions)]
    debug_view_paint: crate::debug_view_paint::DebugViewPaint,
    pub(crate) pending: FastHashMap<ElementId, Widget>,
    pub(crate) order: VecDeque<ElementId>,
    pub(crate) reactive: Rc<RefCell<ReactiveQueue>>,
    pub(crate) builders: FastHashMap<ElementId, Box<dyn FnMut() -> Widget>>,
    pub(crate) handlers: FastHashMap<ActionId, Rc<dyn Fn()>>,
    /// Set when handlers were bound or elements unmounted, so the next
    /// prune scans the tree for live actions; otherwise none can be stale.
    handlers_stale: bool,
    live_action_scratch: FastHashSet<ActionId>,
    pub(crate) legacy_action_handler: Option<Box<dyn FnMut(ActionId)>>,
    pub(crate) hovered_button: Option<ElementId>,
    pub(crate) pressed_button: Option<ElementId>,
    /// The contact currently allowed to drive single-contact controls. Other
    /// contacts still reach retained gesture regions for scale/pan input.
    pub(crate) legacy_pointer: Option<(u64, u64)>,
    packet_contacts: HashMap<PacketContactKey, RawPointerEvent>,
    navigation_pointers: NavigationPointerState,
    predictive_navigation: predictive_navigation::MountedBackGesture,
    deferred_back: predictive_navigation::DeferredBack,
    deferred_packet_events: VecDeque<ConvertedPointerEvent>,
    warm_up_packet_lock: bool,
    warm_up_packets: VecDeque<WarmUpPacketInput>,
    pending_packet_cancels: Option<Rc<PendingPacketCancels>>,
    pub(crate) last_pointer: Offset,
    hover_devices: hover_devices::HoverDevices,
    hover_press_hit: Option<HoverPressHit>,
    touch_resampling: touch_resampling::TouchResampling,
    mouse_cursor_update_handler: Option<Rc<dyn Fn(MouseCursorUpdate)>>,
    hover_hit_revision: u64,
    pub(crate) focused: Option<ElementId>,
    primary_focus_node: Option<FocusNode>,
    focused_view_owner: Option<incular_widgets::ViewController>,
    auxiliary_view: Option<incular_widgets::ViewController>,
    pending_return_from_auxiliary: bool,
    directional_focus_history: Option<DirectionalFocusHistory>,
    primary_focus_changes: incular_core::reactivity::DependencySource,
    parked_focus: Option<ParkedFocus>,
    /// The open modals, each with what had the focus when it took it.
    modal_focus_returns: Vec<(ElementId, ElementId)>,
    // Explicit view-entry focus is distinct from OS chrome activation and
    // application suspend/resume, which have separate retention contracts.
    view_parked_focus: Option<ParkedFocus>,
    pending_view_entry: Option<(incular_platform::WindowFocusDirection, u64)>,
    /// Set only for the currently dispatched portable key's view exit.
    pub(crate) keyboard_traversal_left_view: bool,
    focused_selection_lease: Option<incular_text::FocusedSelectionLease>,
    // A menu builder can exist before EditableText has activated its selection overlay.
    focused_selection_overlay_ready: std::cell::Cell<bool>,
    adopted_focus_epoch: Option<u64>,
    initial_focus: InitialFocus,
    pub(crate) captured_text_field: Option<ElementId>,
    /// A deferred editor tap (mobile touch or a selection-disabled
    /// builder) cannot move the active text input client on Down.
    pending_mobile_text_touch: Option<text_gestures::PendingMobileTextTouch>,
    pub(crate) captured_selectable_text: Option<ElementId>,
    // A transient may close on pointer down before a region's iOS tap is accepted.
    selectable_tap_menu_was_showing: bool,
    selection_gesture_status: Option<incular_widgets::SelectableRegionSelectionStatusNotifier>,
    selectable_keyboard_edge: Option<text_actions::SelectableKeyboardEdge>,
    selectable_taps: Option<text_gestures::SelectableTapRun>,
    selection_edge_scroll: Option<text_gestures::SelectionEdgeScroll>,
    pending_selectable_span_press: Option<text_gestures::SelectableSpanPress>,
    active_selectable_handles: Option<ElementId>,
    active_selectable_toolbar: Option<ElementId>,
    selectable_region_handle_drags: Vec<text_gestures::SelectableRegionHandleDrag>,
    pub(crate) secondary_text_press: Option<text_gestures::SecondaryTextPress>,
    /// `SelectableRegionState._lastSecondaryTapDownPosition`.
    pub(crate) last_selectable_secondary: Option<Offset>,
    /// Consecutive primary taps on a text field (`TapAndPanGestureRecognizer`).
    pub(crate) text_taps: Option<text_gestures::TextTapRun>,
    /// A held text press that may become a long press (`kLongPressTimeout`).
    pub(crate) text_long_press: Option<text_gestures::TextLongPress>,
    /// A press on the focused field's selection handles, until it lifts.
    pub(crate) text_handle_drags: Vec<text_gestures::TextHandleDrag>,
    editable_scroll_drag: Option<text_gestures::EditableScrollDrag>,
    editable_scroll_fling: Option<text_gestures::EditableScrollFling>,
    editable_toolbar_restore: Option<text_gestures::EditableToolbarRestore>,
    editable_toolbar_scroll: Option<text_gestures::EditableToolbarScroll>,
    /// Modifier keys held, from the latest key event (`HardwareKeyboard`).
    pub(crate) keyboard_modifiers: incular_core::Modifiers,
    hardware_keyboard: incular_core::HardwareKeyboardState,
    hardware_key_handlers: incular_core::HardwareKeyHandlers,
    hardware_key_error_handler: Option<Box<dyn Fn(HardwareKeyHandlerError)>>,
    raw_keyboard_listeners: crate::raw_keyboard::RawKeyboardListeners,
    legacy_raw_keyboard: crate::LegacyRawKeyboardState,
    raw_keyboard_error_handler: Option<Box<dyn Fn(crate::RawKeyboardListenerError)>>,
    key_message_route: KeyMessageRoute,
    key_message_error_handler: Option<Box<dyn Fn(KeyMessageHandlerError)>>,
    early_focus_key_handlers: FocusKeyHandlers,
    late_focus_key_handlers: FocusKeyHandlers,
    keyboard_event_debug_listener: Option<DebugListener>,
    /// The focused field, content revision and selection whose caret was
    /// last shown on screen (Flutter's `_scheduleShowCaretOnScreen`).
    pub(crate) caret_reveal_key: Option<CaretRevealKey>,
    caret_reveal_after_inset_growth: bool,
    ime_composition: Option<ImeCompositionOwner>,
    pub(crate) browser_text_input: bool,
    /// Whether the app used the last key press; see
    /// [`Self::key_press_handled`].
    key_press_handled: bool,
    pub(crate) text_histories: FastHashMap<ElementId, UndoHistoryController>,
    undo_groups: Rc<UndoGroups>,
    text_history_epoch: Option<(u64, u64)>,
    pub(crate) text_input_commands: VecDeque<TextInputCommand>,
    mounted_system_context_menu: Option<Box<text_gestures::MountedSystemContextMenu>>,
    android_stylus_handwriting: Option<AndroidStylusHandwritingHost>,
    pub(crate) text_selection_actions: Vec<incular_platform::TextSelectionActionRequest>,
    live_text_start: Option<Rc<LiveTextStart>>,
    process_text_actions: Vec<incular_platform::ProcessTextAction>,
    process_text_requests: Vec<incular_platform::ProcessTextRequest>,
    pending_process_text: FastHashMap<u64, PendingProcessText>,
    /// The style the app or an annotation asked for; `None` until one does.
    pub(crate) system_ui_overlay_style: Option<SystemUiOverlayStyle>,
    /// The style the host last received, so an unchanged style is not sent again.
    pub(crate) system_ui_overlay_style_applied: Option<SystemUiOverlayStyle>,
    /// Commands for the platform undo manager, drained by the host.
    pub(crate) undo_manager_commands: VecDeque<UndoManagerCommand>,
    /// Client, flags, and observation revision last sent with `SetUndoState`.
    pub(crate) reported_undo_state: Option<(ElementId, UndoHistoryState, u64)>,
    /// Mounted (or recently mounted) platform views and their last placement.
    pub(crate) platform_views: std::collections::BTreeMap<PlatformViewId, PlatformViewRecord>,
    pub(crate) platform_view_commands: VecDeque<PlatformViewCommand>,
    platform_view_focus_error_observers: ErrorObservers<PlatformViewFocusError>,
    platform_view_creation_error_observers: ErrorObservers<PlatformViewCreationError>,
    text_input_client: Option<MountedTextInputConnection>,
    last_text_input_client: Option<MountedTextInputConnection>,
    next_text_input_client: u64,
    /// A pencil writes in the focused field.
    handwriting: bool,
    pub(crate) text_input_configuration: Option<TextInputConfiguration>,
    pub(crate) flutter_text_input_view_id: Option<i64>,
    pub(crate) flutter_text_input_binding: Weak<()>,
    sent_flutter_text_input_view_id: Option<i64>,
    text_input_state: Option<TextInputState>,
    // Only a verified local snapshot earns a content stamp. Native input
    // may differ from the controller after formatters reject or alter it.
    text_input_content_stamp: Option<(u64, u64)>,
    pub(crate) text_input_caret_rect: Option<Rect>,
    /// A tap on the focused field asked for the keyboard (Flutter's
    /// `requestKeyboard`); the next client sync sends `Show`.
    pub(crate) text_input_show_requested: bool,
    pub(crate) clipboard: Box<dyn Clipboard>,
    pending_editor_paste: Option<text_actions::PendingEditorPaste>,
    semantic_clipboard_editor: Option<ElementId>,
    semantic_clipboard_needs_refresh: bool,
    next_editor_paste: u64,
    pub(crate) editing_diagnostics: EditingDiagnostics,
    /// Which platform's `DefaultTextEditingShortcuts` table applies.
    pub(crate) text_shortcut_platform: TextShortcutPlatform,
    text_target_platform: TargetPlatform,
    accessibility_focus: ValueNotifier<Option<SemanticNodeId>>,
    briefly_show_password: bool,
    browser_selection: Option<Box<dyn incular_platform::BrowserSelection>>,
    browser_selection_region: Option<ElementId>,
    text_history_keeps_composing_edits: bool,
    pub(crate) frame_requested: bool,
    route_frame_outlets: Vec<Weak<RefCell<crate::RouteOutlet>>>,
    #[cfg(debug_assertions)]
    debug_disable_physical_shape_layers: bool,
    warm_up_frame: Option<incular_animation::scheduler::WarmUpFrame>,
    pub(crate) first_frame: crate::FirstFrameController,
    application_locale: incular_platform::ApplicationLocale,
    pub(crate) submit_window_frame: bool,
    pub(crate) scheduler: Rc<RefCell<tasks::TaskScheduler>>,
    #[cfg(not(target_arch = "wasm32"))]
    file_image_worker: incular_image::FileImageWorker,
    semantics_activation: Option<Rc<crate::semantics_activation::SemanticsActivation>>,
    pub(crate) semantics_publication:
        Option<Box<crate::semantics_publication::SemanticsPublication>>,
    debugger_semantics_handle: Option<crate::SemanticsHandle>,
    semantic_owners_retired: u64,
    pub(crate) environment: Rc<RefCell<RuntimeEnvironment>>,
    lifecycle: ApplicationLifecycle,
    flutter_lifecycle: AppLifecycleBinding,
    frame_availability: incular_animation::scheduler::FrameAvailability,
    pub(crate) lifecycle_observers: Vec<Rc<dyn Fn(LifecycleTransition)>>,
    pub(crate) error_observers: Vec<Rc<dyn Fn(RuntimeErrorReport)>>,
    editing_error_observers: ErrorObservers<incular_widgets::TextEditingCallbackError>,
    editor_clipboard_error_observers: ErrorObservers<EditorClipboardError>,
    pub(crate) environment_generation: u64,
    pub(crate) environment_dependencies: Rc<Cell<EnvironmentFields>>,
    pub(crate) application_root: Option<ElementId>,
    pub(crate) owner_scopes: FastHashMap<ElementId, TaskScope>,
    pub(crate) window_id: Option<WindowId>,
    pub(crate) window_scope: TaskScope,
    /// What every builder but the application root's gives the memos and
    /// effects it uses.
    pub(crate) binding: Rc<ReactiveBinding>,
    pub(crate) window_manager: Option<WindowManager>,
    default_auxiliary_host: Option<Rc<crate::auxiliary_view_host::ApplicationAuxiliaryViewHost>>,
    /// Stable driver identity shared with outlet ownership claims: the id
    /// names this runtime in [`OutletError`](super::route_outlet::OutletError)s,
    /// while the shared ownership doubles as a liveness token — dropping
    /// the runtime releases every claim without a global registry.
    driver_domain: Rc<u64>,
}

/// Kept only for hover-capable presses so a same-position release needn't
/// walk the tree again. A frame or mutable tree borrow invalidates it.
struct HoverPressHit {
    window: u64,
    device: u64,
    pointer: u64,
    position: Offset,
    revision: u64,
    hit: PointerHitTest,
}

impl HoverPressHit {
    fn owns(&self, window: u64, event: RawPointerEvent) -> bool {
        (self.window, self.device, self.pointer) == (window, event.device, event.pointer)
    }
}

fn kind_supports_hover(kind: PointerDeviceKind) -> bool {
    matches!(
        kind,
        PointerDeviceKind::Mouse
            | PointerDeviceKind::Trackpad
            | PointerDeviceKind::Stylus
            | PointerDeviceKind::InvertedStylus
    )
}

fn host_view_id(window: WindowId) -> incular_widgets::ViewId {
    incular_widgets::ViewId::new((u64::from(window.generation()) << 32) | u64::from(window.index()))
}

fn selection_focus_is_active(
    native: ApplicationLifecycle,
    flutter: Option<AppLifecycleState>,
) -> bool {
    matches!(
        native,
        ApplicationLifecycle::Starting | ApplicationLifecycle::Active
    ) && matches!(flutter, None | Some(AppLifecycleState::Resumed))
}

fn flutter_lifecycle_allows_frames(state: Option<AppLifecycleState>) -> bool {
    matches!(
        state,
        None | Some(AppLifecycleState::Resumed | AppLifecycleState::Inactive)
    )
}

/// How often the cursor of a text field blinks on or off.
const PASSWORD_ECHO_TICK: Duration = Duration::from_millis(500);
/// How many of those a character typed into a password field stays readable.
const PASSWORD_ECHO_TICKS: u32 = 3;

fn password_echo_insertion(
    old: &incular_text::TextEditingValue,
    new: &incular_text::TextEditingValue,
) -> Option<usize> {
    if old.composing.is_some() || new.composing.is_some() || !old.selection.is_collapsed() {
        return None;
    }
    // Check that precisely one BMP scalar entered at the old caret. This
    // never guesses which letter to reveal after replacement, paste,
    // formatting, or composition, and never exposes half a surrogate.
    let at = old.selection.base;
    let prefix = old.text.get(..at)?;
    let rest = new.text.strip_prefix(prefix)?;
    let inserted = rest.chars().next()?;
    if inserted.len_utf16() != 1
        || inserted.is_control()
        || rest.get(inserted.len_utf8()..)? != old.text.get(at..)?
    {
        return None;
    }
    Some(at)
}

impl Runtime {
    pub fn new(root: Widget) -> Result<Self, TreeError> {
        Self::with_scheduler(root, tasks::TaskScheduler::new())
    }
    fn with_scheduler(
        root: Widget,
        scheduler: Rc<RefCell<tasks::TaskScheduler>>,
    ) -> Result<Self, TreeError> {
        let window_scope = tasks::TaskScheduler::spawner(&scheduler).scope();
        Self::with_window(
            root,
            scheduler,
            None,
            window_scope,
            None,
            RuntimeEnvironment::default(),
        )
    }

    pub(crate) fn with_window(
        root: Widget,
        scheduler: Rc<RefCell<tasks::TaskScheduler>>,
        window_id: Option<WindowId>,
        window_scope: TaskScope,
        window_manager: Option<WindowManager>,
        initial_environment: RuntimeEnvironment,
    ) -> Result<Self, TreeError> {
        let first_frame =
            crate::FirstFrameController::new(scheduler.borrow().visual_update_notifier());
        Self::with_window_and_reactive(
            root,
            scheduler,
            window_id,
            window_scope,
            window_manager,
            ReactiveQueue::new(),
            first_frame,
            initial_environment,
        )
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "the window constructor wires every runtime service once"
    )]
    pub(crate) fn with_window_and_reactive(
        mut root: Widget,
        scheduler: Rc<RefCell<tasks::TaskScheduler>>,
        window_id: Option<WindowId>,
        window_scope: TaskScope,
        window_manager: Option<WindowManager>,
        reactive: Rc<RefCell<ReactiveQueue>>,
        first_frame: crate::FirstFrameController,
        initial_environment: RuntimeEnvironment,
    ) -> Result<Self, TreeError> {
        let lifecycle = window_manager
            .as_ref()
            .map_or(ApplicationLifecycle::Starting, |manager| {
                manager.application_lifecycle.get()
            });
        let mut flutter_lifecycle = AppLifecycleBinding::default();
        if let Some(state) = window_manager
            .as_ref()
            .and_then(|manager| manager.app_lifecycle.state())
        {
            flutter_lifecycle.transition_to(state);
        }
        let mut frame_availability = incular_animation::scheduler::FrameAvailability::default();
        frame_availability.set_enabled(
            lifecycle.allows_frames() && flutter_lifecycle_allows_frames(flutter_lifecycle.state()),
        );

        #[cfg(not(target_arch = "wasm32"))]
        let highlight_platform = TargetPlatform::current();
        #[cfg(target_arch = "wasm32")]
        let highlight_platform = match TextShortcutPlatform::current() {
            TextShortcutPlatform::Android => TargetPlatform::Android,
            TextShortcutPlatform::Ios => TargetPlatform::Ios,
            TextShortcutPlatform::Linux => TargetPlatform::Linux,
            TextShortcutPlatform::MacOs => TargetPlatform::MacOs,
            TextShortcutPlatform::Windows => TargetPlatform::Windows,
        };
        Self::set_focus_highlight_platform_default(highlight_platform);
        let pending_platform_menu_intents =
            window_manager.as_ref().map_or_else(Rc::default, |manager| {
                manager.pending_platform_menu_intents.clone()
            });
        let mut tree = WidgetTree::new();
        tree.set_selection_focus_active(selection_focus_is_active(lifecycle, None));
        tree.install_platform_menu_intent_sink({
            let pending = Rc::downgrade(&pending_platform_menu_intents);
            let wake = scheduler.borrow().visual_update_notifier();
            move |intent| {
                if let Some(pending) = pending.upgrade() {
                    pending.borrow_mut().push_back((window_id, intent));
                    wake();
                }
            }
        });
        tree.set_environment(initial_environment.clone());
        tree.install_host_view(window_id.map(|window| {
            (
                host_view_id(window),
                incular_widgets::ViewLifecycle::Creating,
            )
        }));
        let default_auxiliary_host = crate::auxiliary_view_host::default_auxiliary_view_host(
            window_manager.as_ref(),
            window_id,
        );
        tree.install_auxiliary_view_host(default_auxiliary_host.clone().map(|host| host as _));
        tree.install_window_registry(crate::window_relations::window_registry(
            window_manager.as_ref(),
        ));
        tree.install_window_scope(None);
        tree.install_visual_update_notifier(scheduler.borrow().visual_update_notifier());
        reactive
            .borrow_mut()
            .install_wake(scheduler.borrow().visual_update_notifier());
        let application_locale = incular_platform::ApplicationLocale::default();
        tree.install_application_locale(application_locale.clone());
        tree.install_first_frame_deferral(incular_widgets::internal::FirstFrameDeferral::new({
            let first_frame = first_frame.clone();
            move |hold| {
                if hold {
                    first_frame.defer_first_frame();
                } else {
                    first_frame.allow_first_frame();
                }
            }
        }));
        let system_sound = incular_platform::SystemSound::default();
        tree.install_system_sound(system_sound.clone());
        let image_spawner = window_id.map_or_else(
            || tasks::TaskScheduler::spawner(&scheduler),
            |window| tasks::TaskScheduler::spawner_for(&scheduler, window),
        );
        let binding = ReactiveBinding::new(&reactive, image_spawner.clone(), window_scope.clone());
        tree.install_build_host(binding.clone());
        let image_scope = window_scope.clone();
        tree.install_image_playback_loader(incular_widgets::internal::ImagePlaybackLoader::new(
            move |bytes, resize| {
                image_spawner.load_memory_animation_in(&image_scope, bytes, resize)
            },
        ));
        #[cfg(not(target_arch = "wasm32"))]
        let file_image_worker = {
            let scheduler = Rc::downgrade(&scheduler);
            incular_image::FileImageWorker::new(move |read| {
                if let Some(scheduler) = scheduler.upgrade() {
                    scheduler.borrow().read_image(read);
                }
            })
        };
        #[cfg(not(target_arch = "wasm32"))]
        let _file_image_scope = file_image_worker.enter();
        tree.enable_hosted_focus();
        let mut handlers = FastHashMap::default();
        root.bind_callbacks(&mut |callback| {
            let action = tree.allocate_action();
            handlers.insert(action, callback);
            action
        });
        tree.mount(root)?;
        for (action, handler) in tree.take_pending_handlers() {
            handlers.insert(action, handler);
        }
        let mut runtime = Self {
            pending_event_processing_us: 0,
            input_clock: None,
            input_embedder_id: 0,
            cursor_blink_deadline: None,
            scrollbar_fade_deadline: None,
            floating_caret: None,
            debug_deterministic_cursor: false,
            #[cfg(debug_assertions)]
            debug_view_paint: Default::default(),
            tree,
            pending_platform_menu_intents,
            system_sound,
            pending: FastHashMap::default(),
            order: VecDeque::new(),
            reactive,
            builders: FastHashMap::default(),
            handlers,
            handlers_stale: false,
            live_action_scratch: FastHashSet::default(),
            legacy_action_handler: None,
            hovered_button: None,
            pressed_button: None,
            legacy_pointer: None,
            packet_contacts: HashMap::new(),
            navigation_pointers: NavigationPointerState::default(),
            predictive_navigation: predictive_navigation::MountedBackGesture::default(),
            deferred_back: predictive_navigation::DeferredBack::default(),
            deferred_packet_events: VecDeque::new(),
            warm_up_packet_lock: false,
            warm_up_packets: VecDeque::new(),
            pending_packet_cancels: None,
            last_pointer: Offset::ZERO,
            hover_devices: hover_devices::HoverDevices::default(),
            hover_press_hit: None,
            touch_resampling: touch_resampling::TouchResampling::default(),
            mouse_cursor_update_handler: None,
            hover_hit_revision: 0,
            focused: None,
            primary_focus_node: None,
            focused_view_owner: None,
            auxiliary_view: None,
            pending_return_from_auxiliary: false,
            directional_focus_history: None,
            primary_focus_changes: incular_core::reactivity::DependencySource::default(),
            parked_focus: None,
            modal_focus_returns: Vec::new(),
            view_parked_focus: None,
            pending_view_entry: None,
            keyboard_traversal_left_view: false,
            focused_selection_lease: None,
            focused_selection_overlay_ready: std::cell::Cell::new(false),
            adopted_focus_epoch: None,
            initial_focus: InitialFocus::AwaitingLayout,
            captured_text_field: None,
            pending_mobile_text_touch: None,
            captured_selectable_text: None,
            selectable_tap_menu_was_showing: false,
            selection_gesture_status: None,
            selectable_keyboard_edge: None,
            selectable_taps: None,
            selection_edge_scroll: None,
            pending_selectable_span_press: None,
            active_selectable_handles: None,
            active_selectable_toolbar: None,
            selectable_region_handle_drags: Vec::new(),
            secondary_text_press: None,
            last_selectable_secondary: None,
            text_taps: None,
            text_long_press: None,
            text_handle_drags: Vec::new(),
            editable_scroll_drag: None,
            editable_scroll_fling: None,
            editable_toolbar_restore: None,
            editable_toolbar_scroll: None,
            keyboard_modifiers: incular_core::Modifiers::empty(),
            hardware_keyboard: incular_core::HardwareKeyboardState::default(),
            hardware_key_handlers: incular_core::HardwareKeyHandlers::default(),
            hardware_key_error_handler: None,
            raw_keyboard_listeners: crate::raw_keyboard::RawKeyboardListeners::default(),
            legacy_raw_keyboard: crate::LegacyRawKeyboardState::default(),
            raw_keyboard_error_handler: None,
            key_message_route: KeyMessageRoute::default(),
            key_message_error_handler: None,
            early_focus_key_handlers: FocusKeyHandlers::default(),
            late_focus_key_handlers: FocusKeyHandlers::default(),
            keyboard_event_debug_listener: None,
            caret_reveal_key: None,
            caret_reveal_after_inset_growth: false,
            ime_composition: None,
            browser_text_input: cfg!(target_arch = "wasm32"),
            key_press_handled: false,
            text_histories: FastHashMap::default(),
            undo_groups: Rc::default(),
            text_history_epoch: None,
            text_input_commands: VecDeque::new(),
            mounted_system_context_menu: None,
            android_stylus_handwriting: None,
            text_selection_actions: Vec::new(),
            live_text_start: None,
            process_text_actions: Vec::new(),
            process_text_requests: Vec::new(),
            pending_process_text: FastHashMap::default(),
            system_ui_overlay_style: None,
            system_ui_overlay_style_applied: None,
            undo_manager_commands: VecDeque::new(),
            reported_undo_state: None,
            platform_views: std::collections::BTreeMap::new(),
            platform_view_commands: VecDeque::new(),
            platform_view_focus_error_observers: Vec::new(),
            platform_view_creation_error_observers: Vec::new(),
            text_input_client: None,
            last_text_input_client: None,
            next_text_input_client: 1,
            handwriting: false,
            text_input_configuration: None,
            flutter_text_input_view_id: None,
            flutter_text_input_binding: Weak::new(),
            sent_flutter_text_input_view_id: None,
            text_input_state: None,
            text_input_content_stamp: None,
            text_input_caret_rect: None,
            text_input_show_requested: false,
            clipboard: Box::new(MemoryClipboard::default()),
            pending_editor_paste: None,
            next_editor_paste: 1,
            semantic_clipboard_editor: None,
            semantic_clipboard_needs_refresh: true,
            editing_diagnostics: EditingDiagnostics::default(),
            text_shortcut_platform: TextShortcutPlatform::current(),
            text_target_platform: TargetPlatform::current(),
            accessibility_focus: ValueNotifier::new(None),
            briefly_show_password: true,
            browser_selection: None,
            browser_selection_region: None,
            text_history_keeps_composing_edits: TargetPlatform::current()
                == TargetPlatform::Android,
            frame_requested: true,
            route_frame_outlets: Vec::new(),
            #[cfg(debug_assertions)]
            debug_disable_physical_shape_layers: false,
            semantics_activation: None,
            semantics_publication: None,
            debugger_semantics_handle: None,
            semantic_owners_retired: 0,
            warm_up_frame: None,
            first_frame,
            submit_window_frame: false,
            scheduler,
            #[cfg(not(target_arch = "wasm32"))]
            file_image_worker,
            environment: Rc::new(RefCell::new(initial_environment)),
            application_locale,
            lifecycle,
            flutter_lifecycle,
            frame_availability,
            lifecycle_observers: Vec::new(),
            error_observers: Vec::new(),
            editing_error_observers: Vec::new(),
            editor_clipboard_error_observers: Vec::new(),
            environment_generation: 0,
            environment_dependencies: Rc::new(Cell::new(EnvironmentFields::empty())),
            application_root: None,
            owner_scopes: FastHashMap::default(),
            window_id,
            window_scope,
            binding,
            window_manager,
            default_auxiliary_host,
            driver_domain: Rc::new(RUNTIME_SEQUENCE.next()),
        };
        // Focus nodes live outside the retained tree so they may be shared by
        // rebuildable descriptors. Resolve the first mounted autofocus listener
        // once the element IDs exist, then keep runtime and node focus mirrored
        // for subsequent keyboard traversal.
        if let Some(autofocus) = runtime.tree.autofocus_element() {
            runtime.set_focus_with_external_selection(Some(autofocus), false);
        }
        Ok(runtime)
    }
    pub(crate) fn publish_window_scope(&mut self, state: incular_widgets::WindowScopeData) {
        self.tree.install_window_scope(Some(state));
        self.frame_requested |= self.tree.has_dirty_dependencies();
    }

    pub(crate) fn refresh_default_auxiliary_view_host(&mut self) {
        let host = crate::auxiliary_view_host::default_auxiliary_view_host(
            self.window_manager.as_ref(),
            self.window_id,
        );
        self.tree
            .install_auxiliary_view_host(host.clone().map(|host| host as _));
        self.default_auxiliary_host = host;
        self.tree
            .install_window_registry(crate::window_relations::window_registry(
                self.window_manager.as_ref(),
            ));
    }

    pub(crate) fn bind_auxiliary_view(&mut self, controller: incular_widgets::ViewController) {
        self.auxiliary_view = Some(controller);
        self.publish_auxiliary_environment(&self.environment());
    }

    /// Whether a `ViewAnchor` owns this window and decides when it closes.
    pub(crate) fn shows_anchored_view(&self) -> bool {
        self.auxiliary_view.is_some()
    }

    fn publish_auxiliary_environment(&self, environment: &RuntimeEnvironment) {
        if let Some(controller) = self.auxiliary_view.as_ref() {
            controller.update_metrics(incular_widgets::ViewMetrics::new(
                environment.physical_width,
                environment.physical_height,
                environment.scale_factor,
            ));
            controller.set_environment(environment.clone());
        }
    }

    pub(crate) fn set_host_view_lifecycle(&mut self, lifecycle: WindowLifecycle) {
        use incular_widgets::ViewLifecycle;
        if matches!(
            lifecycle,
            WindowLifecycle::Unfocused
                | WindowLifecycle::Hidden
                | WindowLifecycle::Closing
                | WindowLifecycle::Closed
        ) {
            self.retire_focused_password_echo();
            // Keys let go of in another window are not reported here.
            self.keyboard_modifiers = incular_core::Modifiers::empty();
        }
        if matches!(
            lifecycle,
            WindowLifecycle::Focused | WindowLifecycle::Unfocused
        ) {
            self.pending_return_from_auxiliary = false;
        }
        let lifecycle = match lifecycle {
            WindowLifecycle::Creating => ViewLifecycle::Creating,
            WindowLifecycle::Visible => ViewLifecycle::Visible,
            WindowLifecycle::Hidden => ViewLifecycle::Hidden,
            WindowLifecycle::Focused => ViewLifecycle::Focused,
            WindowLifecycle::Unfocused => ViewLifecycle::Unfocused,
            WindowLifecycle::Closing => ViewLifecycle::Closing,
            WindowLifecycle::Closed => ViewLifecycle::Closed,
        };
        if self.tree.install_host_view(
            self.window_id
                .map(|window| (host_view_id(window), lifecycle)),
        ) {
            self.frame_requested |= self.tree.has_dirty_dependencies();
        }
        if let Some(controller) = self.auxiliary_view.as_ref() {
            if lifecycle.is_closed() {
                controller.set_lifecycle(ViewLifecycle::Hidden);
            } else {
                controller.set_lifecycle(lifecycle);
            }
        }
    }

    /// Stable identity of this runtime's driver domain, for outlet
    /// ownership diagnostics: pairs with the outlet id to name both sides
    /// of a driver conflict.
    #[must_use]
    pub fn id(&self) -> u64 {
        *self.driver_domain
    }

    /// Liveness token for outlet driver claims. Dies with the runtime, so
    /// teardown releases outlet ownership without any registry.
    pub(crate) fn driver_token(&self) -> Weak<u64> {
        Rc::downgrade(&self.driver_domain)
    }

    /// Starts work owned by this retained root. Component code should prefer
    /// the build context's spawn API so completion lifetime follows its owner.
    #[must_use]
    pub fn spawner(&self) -> RuntimeSpawner {
        self.window_id.map_or_else(
            || tasks::TaskScheduler::spawner(&self.scheduler),
            |window_id| tasks::TaskScheduler::spawner_for(&self.scheduler, window_id),
        )
    }
    /// Sends a `Send` callback from any worker thread to the UI owner. The
    /// callback is never run concurrently with retained-tree mutation.
    #[must_use]
    pub fn dispatcher(&self) -> UiDispatcher {
        self.scheduler.borrow().dispatcher_for(self.window_id)
    }
    /// Returns the application's Tokio handle for advanced libraries. Direct
    /// Tokio tasks have Tokio/application lifetime and are not component-owned.
    #[must_use]
    #[cfg(not(target_arch = "wasm32"))]
    pub fn tokio_handle(&self) -> TokioHandle {
        self.scheduler.borrow().tokio_handle()
    }
    pub fn set_wake_handler(&mut self, wake: std::sync::Arc<dyn RuntimeWake>) {
        crate::tasks::install_scheduled_task_wake(&wake);
        self.scheduler.borrow_mut().set_wake(wake);
    }

    /// Returns the owning normalized window when this runtime is managed by a
    /// multi-window application. Standalone runtimes remain windowless.
    #[must_use]
    pub const fn window_id(&self) -> Option<WindowId> {
        self.window_id
    }

    /// Returns default application-menu bridges retained by this window root.
    /// Native desktop adapters use these after native window creation; normal
    /// application code should use `PlatformMenuBar` instead.
    #[doc(hidden)]
    #[must_use]
    pub fn platform_menu_bindings(&self) -> Vec<PlatformMenuBinding> {
        self.tree.platform_menu_bindings()
    }

    fn dispatch_standalone_platform_menu_intents(&mut self) {
        if self.window_id.is_some() {
            return;
        }
        let intents = std::mem::take(&mut *self.pending_platform_menu_intents.borrow_mut());
        for (_, intent) in intents {
            self.invoke_platform_menu_intent(&intent);
        }
    }

    pub(crate) fn invoke_platform_menu_intent(
        &mut self,
        intent: &incular_widgets::internal::ErasedIntent,
    ) {
        let Some(element) = self.focused_element() else {
            return;
        };
        self.frame_requested |= self
            .tree
            .invoke_erased_action_output_at(element, intent)
            .is_some_and(|output| output.result() == incular_widgets::ActionResult::Handled);
    }

    /// Whether there is native, window-local or application-wide demand for
    /// this window's retained accessibility tree.
    #[must_use]
    pub fn semantics_enabled(&self) -> bool {
        self.semantics_activation
            .as_ref()
            .map_or_else(|| self.tree.semantics_enabled(), |state| state.enabled())
    }

    /// The active window's semantics owner, or `None` with no platform or
    /// application demand. Acquisition and retirement are visible immediately;
    /// layout and projection populate the owner's nodes on the next frame.
    #[must_use]
    pub fn semantics_owner(&mut self) -> Option<&incular_semantics::SemanticsTree> {
        self.sync_semantics_activation();
        self.semantics_enabled().then(|| self.tree.semantics())
    }

    /// Retains accessibility semantics independently of native screen-reader demand.
    pub fn ensure_semantics(&mut self) -> crate::SemanticsHandle {
        let handle = self.semantics_activation().acquire();
        self.sync_semantics_activation();
        handle
    }

    /// Requests an accessibility update for a mounted element's render object
    /// without dirtying its layout or paint. Returns false if the element is
    /// retired or the view is not collecting semantics.
    pub fn mark_needs_semantics_update(&mut self, element: ElementId) -> bool {
        self.sync_semantics_activation();
        let Some(render) = self.tree.render_id(element) else {
            return false;
        };
        if !self.tree.mark_needs_semantics_update(render) {
            return false;
        }
        self.request_frame();
        true
    }

    /// Observes effective enable/disable transitions, not individual requests.
    pub fn on_semantics_enabled_changed(
        &mut self,
        listener: impl Fn(bool) + 'static,
    ) -> crate::SemanticsEnabledSubscription {
        self.semantics_activation().listen(listener, false)
    }

    /// Synchronizes a newly bound native tree with the existing effective
    /// state, then forwards later transitions. The first value is delivered
    /// immediately even when platform demand predated the binding.
    pub fn bind_semantics_tree_enabled(
        &mut self,
        update_native_tree: impl Fn(bool) + 'static,
    ) -> crate::SemanticsEnabledSubscription {
        self.semantics_activation().listen(update_native_tree, true)
    }

    /// Changes the native accessibility host's request without overriding
    /// outstanding application handles.
    pub fn set_platform_semantics_enabled(&mut self, enabled: bool) {
        if let Some(state) = self.semantics_activation.as_ref() {
            state.set_platform(enabled);
            self.sync_semantics_activation();
        } else {
            self.apply_semantics_enabled(enabled);
        }
    }

    /// Draws Flutter-style diagnostic focus outlines in debug builds.
    /// Release builds always leave the scene unchanged.
    pub fn set_debug_paint_focus_boxes(&mut self, enabled: bool) {
        self.frame_requested |= self.tree.set_debug_paint_focus_boxes(enabled);
    }

    /// Enables Flutter-style outlines and scissors markers at active clips
    /// in debug builds. They do not modify the retained child or its hits.
    pub fn set_debug_paint_clip_shapes(&mut self, enabled: bool) {
        self.frame_requested |= self.tree.set_debug_paint_clip_shapes(enabled);
    }

    /// Paints debug bounds and inset diagrams for mounted padding boxes.
    /// The overlay is off by default, and release frames emit no debug paint.
    pub fn set_debug_paint_padding(&mut self, enabled: bool) {
        self.frame_requested |= self.tree.set_debug_paint_padding(enabled);
    }

    /// Whether this runtime draws opt-in render box size outlines.
    #[must_use]
    pub fn debug_paint_size_enabled(&self) -> bool {
        self.tree.debug_paint_size_enabled()
    }

    /// Draws Flutter-style render box outlines and padding in debug frames only.
    pub fn set_debug_paint_size(&mut self, enabled: bool) {
        self.frame_requested |= self.tree.set_debug_paint_size(enabled);
    }

    /// Whether this runtime paints text baseline diagnostics in debug mode.
    #[must_use]
    pub fn debug_paint_baselines_enabled(&self) -> bool {
        self.tree.debug_paint_baselines_enabled()
    }

    /// Draws measured baselines in debug mode, without changing layout.
    pub fn set_debug_paint_baselines(&mut self, enabled: bool) {
        self.frame_requested |= self.tree.set_debug_paint_baselines(enabled);
    }

    /// Whether BoxDecoration shadows are being painted as hard masks.
    #[must_use]
    pub fn debug_disable_box_shadow_blur(&self) -> bool {
        self.tree.debug_disable_box_shadow_blur()
    }

    /// Draws BoxDecoration shadow shapes without blur on the next debug
    /// frame. Color, spread and offset remain unchanged; release builds
    /// ignore the option.
    pub fn set_debug_disable_box_shadow_blur(&mut self, disabled: bool) {
        self.frame_requested |= self.tree.set_debug_disable_box_shadow_blur(disabled);
    }

    /// Whether physical elevations use debug outlines instead of blurred shadows.
    #[must_use]
    pub fn debug_disable_physical_shadows(&self) -> bool {
        self.tree.debug_disable_physical_shadows()
    }

    /// Draws a centered stroke of twice the elevation instead of the
    /// blurred shadow for physical models and paths. Does not act in release.
    pub fn set_debug_disable_physical_shadows(&mut self, disabled: bool) {
        self.frame_requested |= self.tree.set_debug_disable_physical_shadows(disabled);
    }

    /// Whether this debug scene bypasses retained clip layers.
    #[must_use]
    pub fn debug_disable_clip_layers(&self) -> bool {
        self.tree.compositor_layers().debug_disable_clip_layers()
    }

    /// Bypasses retained clips on the next debug frame without repainting
    /// their children. Inline canvas clips remain in the recorded pictures.
    pub fn set_debug_disable_clip_layers(&mut self, disabled: bool) {
        self.frame_requested |= self.tree.set_debug_disable_clip_layers(disabled);
    }

    /// Whether the legacy Flutter physical-shape diagnostic flag is set.
    #[must_use]
    pub fn debug_disable_physical_shape_layers(&self) -> bool {
        #[cfg(debug_assertions)]
        return self.debug_disable_physical_shape_layers;
        #[cfg(not(debug_assertions))]
        false
    }

    /// Changes the legacy diagnostic flag and requests one debug frame.
    /// As in Flutter 3.50.0, the flag does not suppress physical shadows or
    /// clips. Those operations do not use a dedicated physical shape layer.
    pub fn set_debug_disable_physical_shape_layers(&mut self, disabled: bool) {
        #[cfg(debug_assertions)]
        if self.debug_disable_physical_shape_layers != disabled {
            self.debug_disable_physical_shape_layers = disabled;
            self.frame_requested = true;
        }
        #[cfg(not(debug_assertions))]
        let _ = disabled;
    }

    /// Whether the debug compositor is bypassing translucent opacity.
    #[must_use]
    pub fn debug_disable_opacity_layers(&self) -> bool {
        self.tree.compositor_layers().debug_disable_opacity_layers()
    }

    /// Bypasses translucent opacity layers on the next debug frame while
    /// preserving their position. Release builds leave the scene unchanged.
    pub fn set_debug_disable_opacity_layers(&mut self, disabled: bool) {
        self.frame_requested |= self.tree.set_debug_disable_opacity_layers(disabled);
    }

    /// Whether this runtime emits per-render-object layout spans in debug builds.
    #[must_use]
    pub fn debug_profile_layouts_enabled(&self) -> bool {
        self.tree.debug_profile_layouts_enabled()
    }

    /// Enables TRACE spans named `incular.render.layout` for actual layout calls,
    /// including calls that reuse a cached result. This does not request a frame.
    pub fn set_debug_profile_layouts(&mut self, enabled: bool) {
        self.tree.set_debug_profile_layouts(enabled);
    }

    /// Highlights inefficiently decoded images on the next debug frame.
    pub fn set_debug_invert_oversized_images(
        &mut self,
        diagnostics: Option<incular_widgets::DebugOversizedImages>,
    ) {
        let diagnostics = diagnostics.map(|mut diagnostics| {
            diagnostics
                .on_warning
                .get_or_insert_with(|| Rc::new(|warning| tracing::warn!("{warning}")));
            diagnostics
        });
        self.frame_requested |= self.tree.set_debug_invert_oversized_images(diagnostics);
    }

    /// Receives actual debug image paint sizes in this view.
    pub fn set_debug_on_paint_image(
        &mut self,
        observer: Option<incular_widgets::ImagePaintObserver>,
    ) {
        self.tree.set_debug_on_paint_image(observer);
    }

    /// The view's allocated layout bounds in physical pixels. This is
    /// not the compositor's scene bounds: paint-only overflow does not
    /// enlarge the view itself.
    #[must_use]
    pub fn view_paint_bounds(&self) -> Option<Rect> {
        let layout = self.tree.root_layout_size()?;
        let ratio = self.environment().scale_factor;
        Some(Rect::from_origin_size(
            Offset::ZERO,
            Size::new(
                (f64::from(layout.width) * ratio) as f32,
                (f64::from(layout.height) * ratio) as f32,
            ),
        ))
    }

    /// Adds a view-wide debug painter above the retained scene. Like
    /// Flutter's RenderView debug callbacks, registration does not request
    /// a frame. The painter receives logical coordinates and view size.
    /// Release builds do not install a callback.
    #[must_use]
    pub fn debug_add_paint_callback(
        &mut self,
        painter: impl Fn(&mut DisplayList, Size) + 'static,
    ) -> Option<crate::DebugViewPaintSubscription> {
        #[cfg(debug_assertions)]
        {
            Some(self.debug_view_paint.add(painter))
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = painter;
            None
        }
    }

    fn semantics_activation(&mut self) -> &Rc<crate::semantics_activation::SemanticsActivation> {
        self.semantics_activation.get_or_insert_with(|| {
            Rc::new(crate::semantics_activation::SemanticsActivation::new(
                self.tree.semantics_enabled(),
                self.scheduler.borrow().dispatcher_for(self.window_id),
            ))
        })
    }

    pub(crate) fn register_global_semantics(
        &mut self,
        scope: &crate::semantics_activation::GlobalSemanticsActivation,
    ) {
        scope.register(self.semantics_activation());
        self.sync_semantics_activation();
    }

    pub(crate) fn rebind_semantics_dispatcher(&self) {
        if let Some(activation) = &self.semantics_activation {
            activation.rebind_dispatcher(self.scheduler.borrow().dispatcher_for(self.window_id));
        }
    }

    pub(crate) fn unregister_global_semantics(
        &mut self,
        scope: &crate::semantics_activation::GlobalSemanticsActivation,
    ) {
        if let Some(activation) = &self.semantics_activation {
            scope.unregister(activation);
            self.sync_semantics_activation();
        }
    }

    fn sync_semantics_debugger_handle(&mut self) {
        if self.tree.has_semantics_debugger() {
            if self.debugger_semantics_handle.is_none() {
                self.debugger_semantics_handle = Some(self.semantics_activation().acquire());
            }
        } else {
            self.debugger_semantics_handle = None;
        }
    }

    fn dispatch_semantics_debugger_actions(&mut self) {
        if self.tree.has_semantics_debugger() {
            for (position, action) in self.tree.take_semantics_debugger_actions() {
                self.dispatch_semantic_action_at(position, action);
            }
        }
    }

    pub(crate) fn sync_semantics_activation(&mut self) {
        let Some(state) = self.semantics_activation.as_ref() else {
            return;
        };
        let enabled = state.enabled();
        let retired = state.retired_owners();
        if self.semantic_owners_retired != retired {
            // A last-handle drop and a new acquisition can happen in the
            // same UI turn. Never reuse the retired owner's published IDs.
            self.semantic_owners_retired = retired;
            self.apply_semantics_enabled(false);
        }
        self.apply_semantics_enabled(enabled);
    }

    fn apply_semantics_enabled(&mut self, enabled: bool) {
        if self.tree.semantics_enabled() != enabled {
            self.tree.set_semantics_enabled(enabled);
            self.request_frame();
        }
    }

    /// Marks only this retained root for a future presentation.
    pub fn request_frame(&mut self) {
        self.frame_requested = true;
    }

    pub(crate) fn track_route_frames(&mut self, outlet: &Rc<RefCell<crate::RouteOutlet>>) {
        self.route_frame_outlets
            .retain(|entry| entry.strong_count() != 0);
        let outlet = Rc::downgrade(outlet);
        if !self
            .route_frame_outlets
            .iter()
            .any(|entry| entry.ptr_eq(&outlet))
        {
            self.route_frame_outlets.push(outlet);
        }
    }

    /// Drains native text-input commands produced since the last platform
    /// event-loop turn. A desktop runner applies these to Winit; mobile hosts
    /// can translate the same data to their platform text services.
    pub fn take_text_input_commands(&mut self) -> Vec<TextInputCommand> {
        self.collect_autofill_context_completions();
        self.text_input_commands.drain(..).collect()
    }

    /// Drains adaptive text-selection commands for the platform's own UI.
    pub fn take_text_selection_actions(
        &mut self,
    ) -> Vec<incular_platform::TextSelectionActionRequest> {
        std::mem::take(&mut self.text_selection_actions)
    }

    /// Enables the Live Text toolbar action on a supported iOS editor.
    /// The embedder supplies the camera text backend after checking its
    /// availability. Results return through the normal text-input client.
    pub fn set_live_text_input_handler<F, E>(
        &mut self,
        start: impl Fn(TextInputClientId) -> F + 'static,
    ) where
        F: std::future::Future<Output = Result<(), E>> + 'static,
        E: std::fmt::Display,
    {
        self.live_text_start = Some(Rc::new(move |client| {
            let result = start(client);
            Box::pin(async move { result.await.map_err(|error| error.to_string()) })
        }));
    }

    /// Withdraws the host's Live Text capability.
    pub fn clear_live_text_input_handler(&mut self) {
        self.live_text_start = None;
    }

    /// Supplies the ordered actions discovered by the platform for this
    /// window. Native Android selection menus append their localized labels.
    pub fn set_process_text_actions(&mut self, actions: Vec<incular_platform::ProcessTextAction>) {
        self.process_text_actions = actions;
    }

    /// Drains only actions the user chose from the text-selection toolbar.
    pub fn take_process_text_requests(&mut self) -> Vec<incular_platform::ProcessTextRequest> {
        std::mem::take(&mut self.process_text_requests)
    }

    /// Completes one native request. Successful read-only processing closes
    /// the owning region's toolbar without changing its selected text.
    pub fn complete_process_text_request(&mut self, token: u64, succeeded: bool) {
        if succeeded {
            self.complete_process_text_result(token, None);
        } else {
            self.pending_process_text.remove(&token);
        }
    }

    /// Completes a successful native text-processing action. A returned
    /// string replaces the original editable selection if it still owns the
    /// request; read-only requests ignore replacement text.
    pub fn complete_process_text_result(&mut self, token: u64, text: Option<String>) {
        match self.pending_process_text.remove(&token) {
            Some(PendingProcessText::Region(region)) => {
                self.hide_selectable_region_toolbar(region);
            }
            Some(PendingProcessText::Editor {
                field,
                controller_id,
                revision,
                presentation,
                read_only,
            }) => {
                self.adopt_external_focus_change();
                if self.focused != Some(field)
                    || self.tree.text_controller(field).is_none_or(|controller| {
                        controller.editing_identity() != controller_id
                            || controller.editing_revision() != revision
                    })
                    || self.text_field_obscured(field)
                    || self
                        .tree
                        .text_field_context_menu(field)
                        .and_then(|menu| menu.editable_presentation())
                        != Some(presentation)
                {
                    return;
                }
                if !read_only
                    && self.tree.text_field_is_editable(field)
                    && let Some(text) = text
                {
                    self.replace_editor_toolbar_selection(field, &text);
                } else {
                    self.hide_editable_text_toolbar(field, true);
                }
            }
            None => {}
        }
    }

    /// Installs the Android handwriting backend for this window.
    /// The availability check is synchronous and must not re-enter the
    /// runtime. The start callback should enqueue work for the native shell.
    #[doc(hidden)]
    pub fn set_android_stylus_handwriting_handler(
        &mut self,
        is_available: impl Fn() -> bool + 'static,
        start: impl Fn() + 'static,
    ) {
        self.android_stylus_handwriting = Some(AndroidStylusHandwritingHost {
            is_available: Box::new(is_available),
            start: Box::new(start),
        });
    }

    /// Installs a window-local host sink for framework haptic requests.
    /// A host without haptics can leave this unset. The sink should enqueue
    /// or dispatch the effect without blocking the frame.
    pub fn set_haptic_feedback_handler(
        &mut self,
        handler: Option<Rc<dyn Fn(incular_platform::HapticFeedbackType)>>,
    ) {
        self.tree.set_haptic_feedback_handler(handler);
    }

    /// The node a screen reader reads, or read last: Flutter's
    /// `ServicesBinding.accessibilityFocus`. It has nothing to do with
    /// keyboard focus, and stays when the reader leaves the window.
    #[must_use]
    pub fn accessibility_focus(&self) -> &ValueNotifier<Option<SemanticNodeId>> {
        &self.accessibility_focus
    }

    pub(crate) fn text_target_platform(&self) -> TargetPlatform {
        self.text_target_platform
    }

    /// Installs a nonblocking window-local sink for accessibility events,
    /// separate from the retained tree's accessibility state. The optional
    /// node ID identifies node-associated events such as a long press.
    pub fn set_semantics_event_handler(&mut self, handler: Option<SemanticsEventHandler>) {
        self.tree.set_semantics_event_handler(handler);
    }

    fn collect_autofill_context_completions(&mut self) {
        self.text_input_commands.extend(
            self.tree
                .take_autofill_context_completions()
                .into_iter()
                .map(|action| TextInputCommand::FinishAutofillContext { action }),
        );
    }

    /// Drains the platform view commands for this window: each mounted
    /// view's controller commands (creation, forwarded pointers, focus,
    /// disposal) and the placements that changed in the last frame. A host
    /// that cannot show native views drops them; see
    /// [`incular_platform::PlatformViewCompositing`].
    pub fn take_platform_view_commands(&mut self) -> Vec<PlatformViewCommand> {
        self.collect_platform_view_commands();
        self.platform_views
            .retain(|_, record| record.mounted || !record.controller.is_disposed());
        self.platform_view_commands.drain(..).collect()
    }

    /// Drains the platform undo manager commands produced since the last
    /// platform event-loop turn (Flutter's `UndoManager` channel). A host
    /// applies them to the system undo state, or drops them when the system
    /// has none.
    pub fn take_undo_manager_commands(&mut self) -> Vec<UndoManagerCommand> {
        self.sync_undo_manager_state();
        self.undo_manager_commands.drain(..).collect()
    }

    /// Opens a second retained root through the owning application. This can
    /// be called from a build or a UI completion; native creation is queued
    /// for the desktop event-loop callback.
    pub fn open_window(
        &mut self,
        options: WindowOptions,
        root: Widget,
    ) -> Result<WindowHandle, WindowError> {
        self.window_manager
            .as_ref()
            .ok_or(WindowError::ApplicationStopped)?
            .open_window(options, root)
    }

    /// Returns a retained UI capability that callbacks may use to open a
    /// window after this build has returned.
    #[must_use]
    pub fn window_opener(&self) -> Option<WindowOpener> {
        self.window_manager
            .as_ref()
            .cloned()
            .map(|manager| WindowOpener { manager })
    }

    /// Returns a command handle for this retained root's owning native window.
    #[must_use]
    pub fn window_handle(&self) -> Option<WindowHandle> {
        let id = self.window_id?;
        self.window_manager.as_ref()?.handle(id)
    }

    /// Returns the scope cancelled as soon as this window closes. Child
    /// component scopes inherit from it automatically.
    #[must_use]
    pub fn window_task_scope(&self) -> TaskScope {
        self.window_scope.clone()
    }

    /// Starts bounded blocking work. Its completion callback runs later on the
    /// UI thread, so it may safely update a local `Signal` or schedule a build.
    pub fn spawn_blocking<T>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        complete: impl FnOnce(Result<T, TaskFailure>, &mut Runtime) + 'static,
    ) -> TaskHandle
    where
        T: Send + 'static,
    {
        self.spawner()
            .spawn_blocking_in(&self.window_scope, work, complete)
    }
    /// Starts Tokio work cancelled with this window. Use a `BuildContext` for
    /// work whose completion must be tied to a mounted declarative owner.
    pub fn spawn<F, T>(&self, future: F) -> Task<T>
    where
        F: std::future::Future<Output = T> + MaybeSend + 'static,
        T: Send + 'static,
    {
        self.spawner().spawn_in(&self.window_scope, future)
    }
    /// Starts window-scoped Tokio work with a UI-thread completion.
    pub fn spawn_into<F, T>(
        &self,
        future: F,
        complete: impl FnOnce(Result<T, TaskFailure>, &mut Runtime) + 'static,
    ) -> TaskHandle
    where
        F: std::future::Future<Output = T> + MaybeSend + 'static,
        T: Send + 'static,
    {
        self.spawner()
            .spawn_into_in(&self.window_scope, future, complete)
    }
    /// Processes a bounded batch of UI-relevant Tokio completion messages and
    /// dispatch callbacks. Native runners call this only from their user-event
    /// path; it never polls Tokio or implies a redraw.
    pub fn process_runtime_work_at(&mut self, _now: Instant) {
        let scheduler = self.scheduler.clone();
        // Take message-owned work while borrowing the local scheduler, then
        // release that borrow before any UI callback runs. A completion may
        // safely start its next Tokio task without re-entering `RefCell`.
        let work = scheduler.borrow_mut().take_turn();
        for work in work {
            self.process_ui_work(&scheduler, work);
        }
        self.dispatch_standalone_platform_menu_intents();
        // A UI completion may also complete a value a widget build reads,
        // such as a `UiFuture` behind a `FutureBuilder`.
        if self.reactive.borrow().has_work()
            || !self.pending.is_empty()
            || self.tree.has_dirty_dependencies()
        {
            self.frame_requested = true;
        }
    }

    pub(crate) fn process_ui_work(
        &mut self,
        scheduler: &Rc<RefCell<tasks::TaskScheduler>>,
        work: tasks::UiWork,
    ) {
        let mut failures = Vec::new();
        let mut panic_message = None;
        match work {
            tasks::UiWork::Dispatch { callback, .. } => {
                if scheduler.borrow().accepting()
                    && let Err(payload) =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(self)))
                {
                    panic_message = Some(
                        payload
                            .downcast_ref::<String>()
                            .map(String::as_str)
                            .or_else(|| payload.downcast_ref::<&str>().copied())
                            .unwrap_or("non-string runtime dispatch panic")
                            .to_owned(),
                    );
                    failures.push(TaskFailure::Panicked);
                }
            }
            tasks::UiWork::Task(pending) => {
                scheduler.borrow().detach_scope(&pending.control);
                let stale_owner = pending.control.owner_is_stale(self);
                if !scheduler.borrow().accepting() || pending.control.is_cancelled() || stale_owner
                {
                    (pending.discard)();
                    scheduler
                        .borrow_mut()
                        .record_discard(pending.blocking, stale_owner);
                } else {
                    #[cfg(feature = "devtools")]
                    let previous_task_context = DEV_TASK_COMPLETION.with(|context| {
                        let previous = context.get();
                        context.set(true);
                        previous
                    });
                    let failure = (pending.finish)(self);
                    #[cfg(feature = "devtools")]
                    DEV_TASK_COMPLETION.with(|context| context.set(previous_task_context));
                    if let Some(failure) = scheduler
                        .borrow_mut()
                        .record_completion(pending.blocking, failure)
                    {
                        failures.push(failure);
                    }
                }
            }
        }
        for failure in failures {
            let reported = incular_core::ApplicationErrorHook::dispatch(
                &incular_core::FlutterErrorDetails::new(
                    panic_message
                        .take()
                        .unwrap_or_else(|| format!("{failure:?}")),
                )
                .library("runtime")
                .context(incular_core::ErrorDescription::new(
                    "while delivering asynchronous runtime work",
                )),
            );
            if !reported && self.error_observers.is_empty() {
                // Flutter's default FlutterError.onError (presentError) reports
                // the error instead of dropping it; registered observers replace
                // that default.
                incular_core::console_error!("Incular runtime error: {failure:?}");
            }
            for observer in &self.error_observers {
                observer(RuntimeErrorReport {
                    failure: failure.clone(),
                });
            }
        }
        // A UI completion may also complete a value a widget build reads,
        // such as a `UiFuture` behind a `FutureBuilder`.
        if self.reactive.borrow().has_work()
            || !self.pending.is_empty()
            || self.tree.has_dirty_dependencies()
        {
            self.frame_requested = true;
        }
    }
    pub fn process_runtime_work(&mut self) {
        self.process_runtime_work_at(incular_core::time::now());
    }
    #[must_use]
    pub fn runtime_diagnostics(&self) -> RuntimeDiagnostics {
        self.scheduler.borrow().diagnostics()
    }
    /// Compact ownership-facing state for framework diagnostics. Tokio's own
    /// tracing ecosystem remains the source of executor-level telemetry.
    #[must_use]
    pub fn debug_dump(&self) -> String {
        let diagnostics = self.runtime_diagnostics();
        let (application_tasks, owner_tasks) = self.scheduler.borrow().active_ownership();
        format!(
            "Lifecycle: {:?}\nTokio tasks tracked: {}\n  application: {}\n  owner-scoped: {}\nPending UI messages: {}\nEnvironment generation: {}",
            self.lifecycle,
            diagnostics.active_tracked_tasks,
            application_tasks,
            owner_tasks,
            diagnostics
                .ui_messages_enqueued
                .saturating_sub(diagnostics.ui_messages_processed),
            self.environment_generation,
        )
    }
    #[must_use]
    pub fn environment(&self) -> RuntimeEnvironment {
        self.environment.borrow().clone()
    }
    #[must_use]
    pub const fn lifecycle(&self) -> ApplicationLifecycle {
        self.lifecycle
    }
    #[must_use]
    pub const fn environment_generation(&self) -> u64 {
        self.environment_generation
    }
    /// The effective locale published by the view's application scope.
    #[must_use]
    pub fn application_locale(&self) -> Option<incular_config::Locale> {
        self.application_locale.current()
    }

    /// Pulls a locale change for the native host without erasing the value.
    pub fn take_application_locale_update(&self) -> Option<incular_config::Locale> {
        self.application_locale.take_update()
    }

    /// Replaces normalized runtime values from a platform event. Rebuild is
    /// requested only when the declarative root read a changed value.
    pub fn set_environment(&mut self, environment: RuntimeEnvironment) -> bool {
        self.set_environment_with_changes(environment).is_some()
    }

    pub(crate) fn set_environment_with_changes(
        &mut self,
        environment: RuntimeEnvironment,
    ) -> Option<EnvironmentFields> {
        let environment = environment.normalized();
        let previous = self.environment.borrow().clone();
        if previous == environment {
            return None;
        }
        let changed = environment_change_mask(&previous, &environment);
        let landscape = |size: Size| {
            (size.width.is_finite()
                && size.height.is_finite()
                && size.width > 0.
                && size.height > 0.)
                .then_some(size.width > size.height)
        };
        if landscape(previous.viewport)
            .zip(landscape(environment.viewport))
            .is_some_and(|(before, after)| before != after)
        {
            if let Some(field) = self.focused.filter(|&field| self.tree.is_text_field(field))
                && matches!(
                    self.text_shortcut_platform,
                    TextShortcutPlatform::Android | TextShortcutPlatform::Ios
                )
            {
                self.editable_toolbar_restore = None;
                if self.text_shortcut_platform == TextShortcutPlatform::Ios {
                    self.hide_text_field_toolbar_only(field);
                } else {
                    self.hide_text_field_overlays(field);
                }
            }
            if let Some(region) = self
                .active_selectable_toolbar
                .or(self.active_selectable_handles)
            {
                match self.text_target_platform {
                    TargetPlatform::Android => {
                        self.hide_selectable_region_toolbar(region);
                    }
                    TargetPlatform::Ios => {
                        self.hide_selectable_region_toolbar_only(region);
                    }
                    _ => {}
                }
            }
        }
        if environment.view_insets.bottom > previous.view_insets.bottom
            && self
                .focused
                .is_some_and(|field| self.tree.is_text_field(field))
        {
            // Keyboard bounds arrive on successive frames. The focused
            // editor re-reveals on each growth without animating from a
            // stale scroll offset, even when the selection is unchanged.
            self.caret_reveal_after_inset_growth = true;
            self.frame_requested = true;
        }
        *self.environment.borrow_mut() = environment.clone();
        // WidgetTree owns renderer-neutral runtime geometry and direction used
        // by retained policies such as SafeArea and transient placement. Keep
        // that snapshot synchronized even when no declarative environment
        // dependency requires rebuilding the application root.
        let retained_environment_dirty = self.tree.set_environment(environment);
        if self.auxiliary_view.is_some() {
            self.publish_auxiliary_environment(&self.environment());
        }
        self.environment_generation = self
            .environment_generation
            .checked_add(1)
            .expect("runtime environment generation exhausted");
        if retained_environment_dirty {
            self.frame_requested = true;
        }
        if self.environment_dependencies.get().intersects(changed)
            && let Some(root) = self.application_root
        {
            #[cfg(feature = "devtools")]
            self.tree
                .note_invalidation(root, InvalidationCause::EnvironmentChanged);
            let _ = self.rebuild_from_builder(root);
            self.frame_requested = true;
        }
        Some(changed)
    }
    /// Applies one literal lifecycle transition. Host events go through
    /// the ordered platform projection in [`Self::handle_platform_event`].
    pub fn transition_lifecycle(&mut self, lifecycle: ApplicationLifecycle) -> bool {
        if self.lifecycle == lifecycle {
            return false;
        }
        let transition = LifecycleTransition {
            previous: self.lifecycle,
            current: lifecycle,
        };
        self.lifecycle = lifecycle;
        if !matches!(
            lifecycle,
            ApplicationLifecycle::Starting | ApplicationLifecycle::Active
        ) {
            self.retire_focused_password_echo();
        }
        self.frame_availability
            .set_enabled(lifecycle.allows_frames() && self.flutter_lifecycle_allows_frames());
        self.tree
            .set_selection_focus_active(selection_focus_is_active(
                lifecycle,
                self.flutter_lifecycle.state(),
            ));
        self.update_focus_for_lifecycle(lifecycle);
        if lifecycle == ApplicationLifecycle::Active {
            self.invalidate_semantic_clipboard();
        }
        for observer in &self.lifecycle_observers {
            observer(transition);
        }
        if matches!(
            lifecycle,
            ApplicationLifecycle::Stopping | ApplicationLifecycle::Terminated
        ) {
            self.reactive.borrow_mut().clear();
            self.scheduler.borrow_mut().shutdown();
        }
        true
    }
    /// Delivers a StringCodec message from the embedder's `flutter/lifecycle`
    /// channel. Flutter detachment is reversible; it does not stop the native
    /// runtime or replace the platform's separate window focus events.
    pub fn handle_flutter_lifecycle_message(
        &mut self,
        payload: &[u8],
    ) -> Result<(), AppLifecycleError> {
        self.handle_app_lifecycle(AppLifecycleState::from_message(payload)?);
        Ok(())
    }

    /// Enters a Flutter lifecycle state, through those Flutter puts before it.
    pub fn handle_app_lifecycle(&mut self, state: AppLifecycleState) {
        for step in state.path_from(self.flutter_lifecycle.state()) {
            self.enter_app_lifecycle(step);
        }
    }

    /// Enters one state and then tells the observers.
    pub(crate) fn enter_app_lifecycle(&mut self, state: AppLifecycleState) {
        let in_use = selection_focus_is_active(self.lifecycle, Some(state));
        self.tree.set_selection_focus_active(in_use);
        let was_enabled = self.frame_availability.is_enabled();
        let enabled =
            self.lifecycle.allows_frames() && flutter_lifecycle_allows_frames(Some(state));
        self.frame_availability.set_enabled(enabled);
        if enabled && !was_enabled {
            incular_animation::scheduler::schedule_frame();
        }
        if in_use {
            self.update_focus_for_lifecycle(ApplicationLifecycle::Active);
            self.invalidate_semantic_clipboard();
        } else if state != AppLifecycleState::Resumed {
            self.update_focus_for_lifecycle(ApplicationLifecycle::Inactive);
        }
        self.flutter_lifecycle.transition_to(state);
    }

    /// The last known state of the Flutter lifecycle channel, if any.
    #[must_use]
    pub const fn flutter_lifecycle_state(&self) -> Option<AppLifecycleState> {
        self.flutter_lifecycle.state()
    }

    /// Returns lifecycle registration access that can be used during dispatch.
    #[must_use]
    pub fn flutter_lifecycle_observers(&self) -> incular_platform::AppLifecycleObservers {
        self.flutter_lifecycle.observers()
    }

    /// Registers a Flutter lifecycle observer, returning its removal ID.
    pub fn observe_flutter_lifecycle(
        &mut self,
        observer: impl FnMut(AppLifecycleStateChange) + 'static,
    ) -> u64 {
        self.flutter_lifecycle.add_observer(observer)
    }

    /// Removes a Flutter lifecycle observer by its registration ID.
    pub fn remove_flutter_lifecycle_observer(&mut self, registration: u64) -> bool {
        self.flutter_lifecycle.remove_observer(registration)
    }

    /// Restores the initial Flutter lifecycle state for a new test fixture,
    /// without notifying observers, scheduling a frame, or changing native state.
    pub fn reset_flutter_lifecycle_state(&mut self) {
        self.flutter_lifecycle.reset_state();
        self.tree
            .set_selection_focus_active(selection_focus_is_active(self.lifecycle, None));
        self.frame_availability
            .set_enabled(self.lifecycle.allows_frames());
    }

    /// Whether this runtime's native and Flutter policies admit ordinary frames.
    #[must_use]
    pub fn frames_enabled(&self) -> bool {
        self.frame_availability.is_enabled()
    }

    fn flutter_lifecycle_allows_frames(&self) -> bool {
        flutter_lifecycle_allows_frames(self.flutter_lifecycle.state())
    }

    fn handle_platform_lifecycle(&mut self, lifecycle: PlatformLifecycle) {
        use ApplicationLifecycle::{Active, Inactive, Starting, Suspended};

        let target = ApplicationLifecycle::from(lifecycle);
        // Flutter traverses intermediate states when its host skips one.
        // Project those edges on states Incular actually exposes; Hidden
        // and reversible Detached are not aliases for terminal states.
        if self.lifecycle == Starting && matches!(target, Inactive | Suspended) {
            self.transition_lifecycle(Active);
        }
        if matches!(
            (self.lifecycle, target),
            (Active, Suspended) | (Suspended, Active)
        ) {
            self.transition_lifecycle(Inactive);
        }
        self.transition_lifecycle(target);
    }

    fn update_focus_for_lifecycle(&mut self, lifecycle: ApplicationLifecycle) {
        match lifecycle {
            ApplicationLifecycle::Inactive | ApplicationLifecycle::Suspended
                if cfg!(target_arch = "wasm32")
                    || !matches!(
                        self.text_shortcut_platform,
                        TextShortcutPlatform::Android | TextShortcutPlatform::Ios
                    ) =>
            {
                if let Some(target) = self.focused {
                    self.parked_focus = Some(ParkedFocus {
                        target,
                        node: self.tree.focus_node_at(target),
                    });
                    // Parking replaces a request already queued at the time of
                    // deactivation. Requests made after that boundary may win.
                    self.tree.clear_hosted_focus_requests();
                    self.set_focus(None);
                }
            }
            ApplicationLifecycle::Active => {
                if let Some(parked) = self.parked_focus.take()
                    && self.focused.is_none()
                {
                    self.adopt_external_focus_change();
                    if self.focused.is_none()
                        && self.tree.can_request_focus(parked.target)
                        && self.tree.focus_node_at(parked.target) == parked.node
                    {
                        // Restoring the same editor is not traversal; preserve
                        // its caret or selected range instead of selecting all.
                        self.set_focus_with_external_selection(Some(parked.target), false);
                    }
                }
            }
            ApplicationLifecycle::Stopping | ApplicationLifecycle::Terminated => {
                self.parked_focus = None;
            }
            _ => {}
        }
    }

    /// Applies a structured host view-focus event. Ordinary native window
    /// activation continues to update chrome without changing traversal.
    pub(crate) fn handle_view_focus_entry(
        &mut self,
        focused: bool,
        direction: incular_platform::WindowFocusDirection,
    ) {
        use incular_platform::WindowFocusDirection as Direction;
        self.pending_view_entry = None;
        if !focused {
            if let Some(target) = self.focused {
                self.view_parked_focus = Some(ParkedFocus {
                    target,
                    node: self.tree.focus_node_at(target),
                });
            }
            self.tree.clear_hosted_focus_requests();
            self.set_focus(None);
        } else if direction == Direction::Undefined {
            // Accessibility can select a child before the host activates
            // the view. That newer request wins over the parked child.
            self.adopt_external_focus_change();
            if let Some(parked) = self.view_parked_focus.take()
                && self.focused.is_none()
                && self.tree.can_request_focus(parked.target)
                && self.tree.focus_node_at(parked.target) == parked.node
            {
                self.set_focus_with_external_selection(Some(parked.target), false);
            }
        } else {
            self.view_parked_focus = None;
            self.tree.clear_hosted_focus_requests();
            // Resolve after layout so newly built entries and traversal
            // geometry are both available on the first native view frame.
            self.pending_view_entry = Some((direction, self.tree.focus_epoch()));
            self.request_frame();
        }
    }

    fn settle_view_focus_entry(&mut self) {
        if let Some((direction, _)) = self.pending_view_entry.take() {
            let reverse = direction == incular_platform::WindowFocusDirection::Backward;
            let next = self.tree.resolve_sequential_focus(None, reverse);
            self.apply_sequential_focus(next, reverse, None);
        }
    }

    pub fn observe_lifecycle(&mut self, observer: impl Fn(LifecycleTransition) + 'static) {
        self.lifecycle_observers.push(Rc::new(observer));
    }
    pub fn observe_runtime_error(&mut self, observer: impl Fn(RuntimeErrorReport) + 'static) {
        self.error_observers.push(Rc::new(observer));
    }
    /// Observes host input failures and caught application callback panics.
    /// Panic messages are reported instead of escaping the native input loop
    /// when the build supports unwinding.
    pub fn observe_text_editing_error(
        &mut self,
        observer: impl Fn(&incular_widgets::TextEditingCallbackError) + 'static,
    ) {
        self.editing_error_observers.push(Rc::new(observer));
    }

    /// Observes a native host's terminal creation failure for an embedded view.
    pub fn observe_platform_view_creation_error(
        &mut self,
        observer: impl Fn(&PlatformViewCreationError) + 'static,
    ) {
        self.platform_view_creation_error_observers
            .push(Rc::new(observer));
    }

    /// Observes failures from a native embedded view's focus or text-client
    /// operation. The application receives the view ID and host error.
    pub fn observe_platform_view_focus_error(
        &mut self,
        observer: impl Fn(&PlatformViewFocusError) + 'static,
    ) {
        self.platform_view_focus_error_observers
            .push(Rc::new(observer));
    }

    /// Observes clipboard failures from editor commands and shortcuts.
    /// Missing clipboard text is ordinary and does not emit a failure.
    pub fn observe_editor_clipboard_error(
        &mut self,
        observer: impl Fn(&EditorClipboardError) + 'static,
    ) {
        self.editor_clipboard_error_observers
            .push(Rc::new(observer));
    }

    fn report_editor_clipboard_error(&self, report: EditorClipboardError) {
        let reported = incular_core::ApplicationErrorHook::dispatch(
            &incular_core::FlutterErrorDetails::new(report.error.to_string())
                .library("runtime")
                .context(incular_core::ErrorDescription::new(
                    "while accessing the editor clipboard",
                )),
        );
        if !reported && self.editor_clipboard_error_observers.is_empty() {
            framework_fallback_error!(operation = ?report.operation, error = %report.error, "{}", report.operation.context());
        }
        for observer in &self.editor_clipboard_error_observers {
            observer(&report);
        }
    }

    /// Cancels runtime-owned work and prevents later queued callbacks from
    /// touching retained state. Native runners should call this before their
    /// renderer/window teardown.
    pub fn shutdown(&mut self) {
        self.system_sound.unbind_host();
        if self.focused.is_some() {
            self.set_focus(None);
        } else {
            self.cancel_ime_composition();
            self.sync_text_input_client();
        }
        self.tree.cancel_all_gesture_streams();
        self.packet_contacts.clear();
        self.navigation_pointers = NavigationPointerState::default();
        self.predictive_navigation.cancel();
        self.deferred_packet_events.clear();
        self.warm_up_packets.clear();
        self.warm_up_packet_lock = false;
        self.pending_packet_cancels = None;
        self.captured_text_field = None;
        self.captured_selectable_text = None;
        self.selectable_region_handle_drags.clear();
        self.selectable_keyboard_edge = None;
        self.finalize_selectable_gesture();
        self.selectable_taps = None;
        self.hovered_button = None;
        self.pressed_button = None;
        self.legacy_pointer = None;
        self.text_histories.clear();
        self.text_history_epoch = None;
        self.tree.release_edit_subscriptions();
        let _ = self.transition_lifecycle(ApplicationLifecycle::Stopping);
        for (_, scope) in self.owner_scopes.drain() {
            scope.cancel();
        }
        self.scheduler.borrow_mut().shutdown();
        self.lifecycle = ApplicationLifecycle::Terminated;
    }

    /// Releases window-owned subscriptions and callback state without
    /// stopping the shared application scheduler. `Application` calls this
    /// before dropping a closed retained root.
    pub(crate) fn dispose_window(&mut self) {
        self.system_sound.unbind_host();
        if self.focused.is_some() {
            self.set_focus(None);
        } else {
            self.cancel_ime_composition();
            self.sync_text_input_client();
        }
        self.tree.cancel_all_gesture_streams();
        self.packet_contacts.clear();
        self.navigation_pointers = NavigationPointerState::default();
        self.predictive_navigation.cancel();
        self.deferred_packet_events.clear();
        self.warm_up_packets.clear();
        self.warm_up_packet_lock = false;
        self.pending_packet_cancels = None;
        self.tree.release_edit_subscriptions();
        self.legacy_pointer = None;
        self.window_scope.cancel();
        for (_, scope) in self.owner_scopes.drain() {
            scope.cancel();
        }
        self.reactive.borrow_mut().clear();
        self.builders.clear();
        self.pending.clear();
        self.order.clear();
        self.handlers.clear();
        self.legacy_action_handler = None;
        self.text_histories.clear();
        self.text_history_epoch = None;
        self.text_input_commands.clear();
        self.undo_manager_commands.clear();
        for record in self.platform_views.values() {
            record.controller.dispose();
        }
        self.platform_views.clear();
        self.platform_view_commands.clear();
        self.reported_undo_state = None;
        self.text_input_client = None;
        self.last_text_input_client = None;
        self.text_input_configuration = None;
        self.text_input_state = None;
        self.text_input_content_stamp = None;
        self.text_input_caret_rect = None;
        self.captured_text_field = None;
        self.captured_selectable_text = None;
        self.selectable_region_handle_drags.clear();
        self.selectable_keyboard_edge = None;
        self.finalize_selectable_gesture();
        self.selectable_taps = None;
        self.hovered_button = None;
        self.pressed_button = None;
    }
    /// System sound requests for this runtime's window.
    #[must_use]
    pub fn system_sound(&self) -> incular_platform::SystemSound {
        self.system_sound.clone()
    }

    /// Evaluates mounted plain text against a captured frame for this view.
    #[must_use]
    pub fn evaluate_text_contrast(
        &self,
        image: incular_semantics::ContrastImage<'_>,
        settings: incular_semantics::TextContrastSettings,
    ) -> Vec<incular_semantics::TextContrastViolation> {
        image.evaluate_text(
            self.tree.semantics(),
            self.tree.text_contrast_candidates(),
            settings,
        )
    }

    /// Finds a missing mounted Title in this view for accessibility tooling.
    #[must_use]
    pub fn evaluate_application_title(&self) -> Option<incular_widgets::MissingApplicationTitle> {
        self.tree.evaluate_application_title()
    }

    #[must_use]
    pub fn tree(&self) -> &WidgetTree {
        &self.tree
    }

    #[cfg(feature = "devtools")]
    pub(crate) fn devtools_reactive_root(&self) -> ReactiveRootId {
        self.reactive.borrow().root
    }
    #[must_use]
    pub fn tree_mut(&mut self) -> &mut WidgetTree {
        self.hover_press_hit = None;
        &mut self.tree
    }

    /// Registers an embedder's default spelling service for editors that
    /// opt in without supplying their own service.
    pub fn set_default_spell_check_provider(
        &mut self,
        provider: Option<incular_widgets::DefaultSpellCheckProvider>,
    ) {
        self.tree.set_default_spell_check_provider(provider);
        self.frame_requested = true;
    }

    /// Returns the effective capture-protection policy contributed by the
    /// mounted retained tree. The window/application boundary is responsible
    /// for forwarding changes to its native adapter.
    #[must_use]
    pub fn content_sensitivity(&self) -> incular_config::ContentSensitivity {
        self.tree.content_sensitivity()
    }

    /// Visible transient portals after the latest layout. Desktop adapters use
    /// this retained snapshot to bind popup presentation to the owning window
    /// without coupling controls to a native event loop.
    #[must_use]
    pub fn transient_surfaces(&self) -> Vec<incular_widgets::TransientSurfaceSnapshot> {
        self.tree.transient_surfaces()
    }

    /// Updates the parent-local logical rectangle that confirmed native
    /// transient hosts may use for collision placement.
    pub fn set_native_transient_bounds(&mut self, bounds: Option<incular_core::Rect>) -> bool {
        let changed = self.tree.set_native_transient_bounds(bounds);
        self.frame_requested |= changed;
        changed
    }

    /// Updates the set of retained transients whose native hosts have completed
    /// negotiation. A presentation change requests a frame so placement,
    /// semantics, hit testing, and rendering switch coordinate spaces together.
    pub fn set_native_transient_presentations(
        &mut self,
        ids: impl IntoIterator<Item = incular_widgets::TransientSurfaceId>,
    ) -> bool {
        let changed = self.tree.set_native_transient_presentations(ids);
        self.frame_requested |= changed;
        changed
    }

    /// Applies a framework-level transient dismissal cause without changing
    /// native focus ownership. Controllers receive the callback and the normal
    /// retained rebuild path removes their popup subtree.
    pub fn dismiss_transients(&mut self, reason: incular_widgets::TransientDismissReason) -> bool {
        let dismissed = self.tree.dismiss_transients(reason) > 0;
        self.frame_requested |= dismissed;
        dismissed
    }
    #[cfg(feature = "devtools")]
    pub(crate) fn devtools_edit_property(
        &mut self,
        id: incular_devtools_protocol::DevWidgetId,
        name: &str,
        value: &incular_devtools_protocol::DebugValue,
    ) -> bool {
        let edit = self.tree.devtools_edit_property(id, name, value);
        self.frame_requested |= edit == incular_widgets::devtools::DevEdit::Applied;
        edit != incular_widgets::devtools::DevEdit::Rejected
    }
    #[cfg(feature = "devtools")]
    pub(crate) fn devtools_revert_property(
        &mut self,
        id: incular_devtools_protocol::DevWidgetId,
        name: &str,
        original: &incular_devtools_protocol::DebugValue,
    ) -> bool {
        let edit = self.tree.devtools_revert_property(id, name, original);
        self.frame_requested |= edit == incular_widgets::devtools::DevEdit::Applied;
        edit != incular_widgets::devtools::DevEdit::Rejected
    }
    /// Sets the animation-only time scale for this retained root. Runtime
    /// messages, Tokio tasks and profiler wall-clock measurements remain on
    /// the platform monotonic clock.
    pub fn set_animation_time_scale(&mut self, scale: f32) {
        self.tree.set_animation_time_scale(scale);
    }
    #[must_use]
    pub fn focused_element(&self) -> Option<ElementId> {
        self.focused
    }
    /// Describes the currently mounted keyboard focus hierarchy.
    #[must_use]
    pub fn debug_describe_focus_tree(&self) -> String {
        self.tree.debug_describe_focus_tree()
    }

    /// Enables or disables focus-change diagnostics for this window.
    pub fn set_debug_focus_changes(&mut self, sink: Option<FocusDebugSink>) {
        self.tree.set_debug_focus_changes(sink);
    }

    /// Observes changes of this window's primary focus, after focus state
    /// and the text input client have both been updated. Retain the token
    /// for as long as the callback should remain registered.
    pub fn observe_primary_focus(
        &self,
        callback: impl Fn() + 'static,
    ) -> incular_core::reactivity::Subscription {
        self.primary_focus_changes.subscribe((), callback)
    }

    /// Dispatches an owned semantic action through the same control state used
    /// by pointer and keyboard input. Native adapters queue these requests;
    /// they never borrow mutable element storage. Eligibility reuses the
    /// existing owners: explicit semantic callbacks always execute;
    /// built-in Activate additionally requires the advertisement predicate
    /// (enabled button with a bound callback), matching the pointer and
    /// keyboard paths, which never see a disabled button past their own
    /// enabled gate. SetText requires an editable field while SetSelection
    /// requires only a controller — selection stays available in read-only
    /// and disabled fields on every input path. Focus accepts only targets
    /// the tree's own focusability owner admits (`can_request_focus`:
    /// enabled controls, selectable text, or a focus node, unobstructed by
    /// `exclude_focus` or a hidden IndexedStack slot), with an
    /// already-focused valid target still reporting success; `set_focus`
    /// remains the single focus owner for all paths.
    pub fn dispatch_semantic_action(
        &mut self,
        node: SemanticNodeId,
        action: SemanticAction,
    ) -> bool {
        self.dispatch_semantic_action_inner(node, action, false)
    }

    /// A native client can hold a node published before keyboard focus moved.
    /// Built-in text actions must still be permitted by the current editor.
    pub(crate) fn dispatch_native_semantic_action(
        &mut self,
        node: SemanticNodeId,
        action: SemanticAction,
    ) -> bool {
        self.dispatch_semantic_action_inner(node, action, true)
    }

    fn dispatch_semantic_action_inner(
        &mut self,
        node: SemanticNodeId,
        action: SemanticAction,
        from_native: bool,
    ) -> bool {
        self.sync_semantics_activation();
        if !self.semantics_enabled() {
            return false;
        }
        if action == SemanticAction::DidGainAccessibilityFocus {
            self.accessibility_focus.set_value(Some(node));
        }
        if let Some(gesture) = self.tree.semantic_paragraph_gesture(node, action.kind()) {
            if let Some(bounds) = self.tree.semantics().node(node).map(|node| node.bounds) {
                let _ = self
                    .tree
                    .notify_tap_regions_of_semantic_action(bounds, self.input_now());
            }
            self.tree.note_semantic_action();
            gesture.invoke();
            self.frame_requested = true;
            return true;
        }
        let Some(element) = self.tree.element_for_semantic_node(node) else {
            let handled = action == SemanticAction::ShowOnScreen
                && (self.tree.semantic_show_paragraph_fragment_on_screen(node)
                    || self.tree.semantic_show_table_row_on_screen(node));
            if handled {
                self.tree.note_semantic_action();
                self.frame_requested = true;
            }
            return handled;
        };
        let element = self.tree.semantic_action_element(element, &action);
        // A native adapter may still hold a node ID announced before the
        // mask changed. Reject that request without invoking callbacks or
        // synthesizing a TapRegion event.
        let kind = action.kind();
        if !kind.is_accessibility_focus_notification() && self.tree.pointer_actions_blocked(element)
        {
            return false;
        }
        if let SemanticAction::ScrollToOffset { x, y } = &action
            && (!x.is_finite() || !y.is_finite())
        {
            return false;
        }
        if matches!(action, SemanticAction::Activate | SemanticAction::LongPress)
            && let Some(bounds) = self.tree.semantics().node(node).map(|node| node.bounds)
        {
            let notified = self
                .tree
                .notify_tap_regions_of_semantic_action(bounds, self.input_now());
            self.frame_requested |= notified;
        }
        self.tree.note_semantic_action();
        if matches!(
            action,
            SemanticAction::Focus
                | SemanticAction::ShowOnScreen
                | SemanticAction::ScrollToOffset { .. }
                | SemanticAction::DidGainAccessibilityFocus
                | SemanticAction::DidLoseAccessibilityFocus
                | SemanticAction::SetText(_)
                | SemanticAction::SetSelection { .. }
                | SemanticAction::Copy
                | SemanticAction::Cut
                | SemanticAction::Paste
                | SemanticAction::Expand
                | SemanticAction::Collapse
                | SemanticAction::MoveCursorForwardByCharacter { .. }
                | SemanticAction::MoveCursorBackwardByCharacter { .. }
                | SemanticAction::MoveCursorForwardByWord { .. }
                | SemanticAction::MoveCursorBackwardByWord { .. }
        ) && let Some(callback) = self.tree.semantic_bound_callback(element, kind)
        {
            if !self
                .tree
                .semantics()
                .node(node)
                .is_some_and(|node| node.actions.contains(&kind))
            {
                return false;
            }
            callback(action);
            if kind == incular_semantics::SemanticActionKind::Focus {
                self.show_keyboard_again(node, element);
            }
            self.frame_requested = true;
            return true;
        }
        // Check the live keyboard target, not the last semantic snapshot.
        // An explicit application handler above is independent of focus.
        let merged_editor = self.tree.merged_semantic_text_editor(element, kind);
        let element = merged_editor.unwrap_or(element);
        if (from_native || merged_editor.is_some())
            && match kind {
                incular_semantics::SemanticActionKind::SetText => self.focused != Some(element),
                incular_semantics::SemanticActionKind::SetSelection => {
                    self.focused != Some(element)
                        || !self.tree.text_field_keyboard_selection_enabled(element)
                }
                _ => false,
            }
        {
            return false;
        }
        let previous_selection = match kind {
            incular_semantics::SemanticActionKind::SetText
            | incular_semantics::SemanticActionKind::SetSelection
            | incular_semantics::SemanticActionKind::MoveCursorForwardByCharacter
            | incular_semantics::SemanticActionKind::MoveCursorBackwardByCharacter
            | incular_semantics::SemanticActionKind::MoveCursorForwardByWord
            | incular_semantics::SemanticActionKind::MoveCursorBackwardByWord => {
                self.observed_editor_selection(element)
            }
            _ => None,
        };
        let _notifications = previous_selection
            .and_then(|_| self.tree.text_controller(element))
            .map(|controller| controller.batch_user_edit_notifications());
        let handled = match action {
            SemanticAction::Focus => {
                let blocked = self.tree.semantics().node(node).is_some_and(|node| {
                    node.state.accessibility_focus_block_type.blocks_focus()
                        || node.state.declared_input_focusable() == Some(false)
                });
                if !blocked && let Some(target) = self.tree.semantic_focus_target(element) {
                    self.show_keyboard_again(node, element);
                    self.set_focus(Some(target));
                    true
                } else {
                    false
                }
            }
            SemanticAction::Activate => {
                self.show_keyboard_again(node, element);
                self.tree
                    .semantic_activation_target(element)
                    .is_some_and(|target| {
                        if let Some(callback) = self.tree.semantic_action_callback(
                            target,
                            incular_semantics::SemanticActionKind::Activate,
                        ) {
                            callback();
                            true
                        } else {
                            self.tree
                                .action_for_element(target)
                                .is_some_and(|action| self.activate_action(action))
                        }
                    })
            }
            SemanticAction::Dismiss => self
                .tree
                .semantic_action_callback(element, incular_semantics::SemanticActionKind::Dismiss)
                .is_some_and(|callback| {
                    callback();
                    true
                }),
            SemanticAction::SetText(text) => {
                if !self.tree.text_field_is_editable(element) {
                    false
                } else {
                    self.tree
                        .text_controller(element)
                        .map(|controller| {
                            // Flutter's SetText handler is a user edit
                            // (RenderEditable._handleSetText calls
                            // userUpdateTextEditingValue), so input formatters
                            // and onChanged run. Programmatic set_text does not.
                            let length = controller.text_len();
                            let end = text.len();
                            controller.apply_delta(&incular_text::TextEditingDelta {
                                range: TextRange::new(0, length),
                                replacement: text,
                                selection: Some(TextSelection::collapsed(end)),
                                composing: None,
                            });
                            true
                        })
                        .unwrap_or(false)
                }
            }
            SemanticAction::SetSelection { base, extent } => self
                .tree
                .text_controller(element)
                .map(|controller| {
                    let length = controller.text_len();
                    controller.set_selection(TextSelection {
                        base: base.min(length),
                        extent: extent.min(length),
                    });
                    true
                })
                .unwrap_or(false),
            SemanticAction::ScrollToOffset { x, y } => self
                .tree
                .semantic_grid_scroll(element, node, &SemanticAction::ScrollToOffset { x, y })
                .unwrap_or_else(|| self.tree.semantic_scroll_to_offset(element, x, y)),
            SemanticAction::ScrollForward => self
                .tree
                .semantic_action_callback(
                    element,
                    incular_semantics::SemanticActionKind::ScrollForward,
                )
                .map(|callback| {
                    callback();
                    true
                })
                .unwrap_or_else(|| {
                    self.tree
                        .semantic_grid_scroll(element, node, &SemanticAction::ScrollForward)
                        .unwrap_or_else(|| self.tree.semantic_scroll(element, true))
                }),
            SemanticAction::ScrollBackward => self
                .tree
                .semantic_action_callback(
                    element,
                    incular_semantics::SemanticActionKind::ScrollBackward,
                )
                .map(|callback| {
                    callback();
                    true
                })
                .unwrap_or_else(|| {
                    self.tree
                        .semantic_grid_scroll(element, node, &SemanticAction::ScrollBackward)
                        .unwrap_or_else(|| self.tree.semantic_scroll(element, false))
                }),
            direction @ (SemanticAction::ScrollLeft
            | SemanticAction::ScrollRight
            | SemanticAction::ScrollUp
            | SemanticAction::ScrollDown) => self
                .tree
                .semantic_action_callback(element, direction.kind())
                .map(|callback| {
                    callback();
                    true
                })
                .unwrap_or_else(|| {
                    self.tree
                        .semantics()
                        .node(node)
                        .is_some_and(|semantic| semantic.actions.contains(&direction.kind()))
                        && self
                            .tree
                            .semantic_grid_scroll(element, node, &direction)
                            .unwrap_or_else(|| {
                                self.tree
                                    .semantic_scroll_direction(element, direction.kind())
                            })
                }),
            SemanticAction::Increment => self
                .tree
                .semantic_action_callback(element, incular_semantics::SemanticActionKind::Increment)
                .map(|callback| {
                    callback();
                    true
                })
                .unwrap_or_else(|| self.tree.dispatch_semantic_increment(element, true)),
            SemanticAction::Decrement => self
                .tree
                .semantic_action_callback(element, incular_semantics::SemanticActionKind::Decrement)
                .map(|callback| {
                    callback();
                    true
                })
                .unwrap_or_else(|| self.tree.dispatch_semantic_increment(element, false)),
            SemanticAction::LongPress => self
                .tree
                .semantic_action_callback(element, incular_semantics::SemanticActionKind::LongPress)
                .map(|callback| {
                    callback();
                    true
                })
                .unwrap_or(false),
            SemanticAction::MoveCursorForwardByCharacter { extend_selection }
            | SemanticAction::MoveCursorBackwardByCharacter { extend_selection }
            | SemanticAction::MoveCursorForwardByWord { extend_selection }
            | SemanticAction::MoveCursorBackwardByWord { extend_selection } => {
                let supported = self
                    .tree
                    .semantics()
                    .node(node)
                    .is_some_and(|node| node.actions.contains(&kind));
                let forward = matches!(
                    kind,
                    incular_semantics::SemanticActionKind::MoveCursorForwardByCharacter
                        | incular_semantics::SemanticActionKind::MoveCursorForwardByWord
                );
                let by_word = matches!(
                    kind,
                    incular_semantics::SemanticActionKind::MoveCursorForwardByWord
                        | incular_semantics::SemanticActionKind::MoveCursorBackwardByWord
                );
                supported
                    && self.tree.move_text_accessibility_cursor(
                        element,
                        forward,
                        by_word,
                        extend_selection,
                    )
            }
            SemanticAction::Copy | SemanticAction::Cut => {
                let supported = self
                    .tree
                    .semantics()
                    .node(node)
                    .is_some_and(|node| node.actions.contains(&kind));
                supported
                    && self.focused == Some(element)
                    && self.tree.text_field_keyboard_selection_enabled(element)
                    && if action == SemanticAction::Copy {
                        self.copy_text_selection(
                            element,
                            incular_text::SelectionChangedCause::Toolbar,
                        )
                    } else {
                        self.cut_text_selection(
                            element,
                            incular_text::SelectionChangedCause::Toolbar,
                        )
                    }
            }
            SemanticAction::Paste => {
                self.focused == Some(element)
                    && self.tree.text_field_allows_semantic_paste(element)
                    && self
                        .tree
                        .semantics()
                        .node(node)
                        .is_some_and(|node| node.actions.contains(&kind))
                    && self
                        .paste_text_selection(element, incular_text::SelectionChangedCause::Toolbar)
            }
            SemanticAction::Expand
            | SemanticAction::Collapse
            | SemanticAction::DidGainAccessibilityFocus
            | SemanticAction::DidLoseAccessibilityFocus => false,
            SemanticAction::ShowOnScreen => self.tree.semantic_show_on_screen(element),
            SemanticAction::Custom(id) => self
                .tree
                .custom_semantic_action_callback(element, id)
                .is_some_and(|callback| {
                    callback();
                    true
                }),
        };
        if handled {
            self.report_editor_selection_delta(
                element,
                previous_selection,
                incular_text::SelectionChangedCause::Keyboard,
            );
            self.frame_requested = true;
        }
        handled
    }
    /// Dispatches an action to the retained semantic target at a window
    /// position. Positions are logical pixels, like other Runtime input.
    /// A position with no node supporting the action is left untouched.
    pub fn dispatch_semantic_action_at(
        &mut self,
        position: Offset,
        action: SemanticAction,
    ) -> bool {
        self.tree
            .semantic_action_target_at(position, &action)
            .is_some_and(|node| self.dispatch_semantic_action(node, action))
    }

    #[must_use]
    pub fn focus_diagnostics(&self) -> FocusDiagnostics {
        FocusDiagnostics {
            focused_element: self.focused,
            text_pointer_capture: self.captured_text_field,
        }
    }
    #[must_use]
    pub const fn editing_diagnostics(&self) -> EditingDiagnostics {
        self.editing_diagnostics
    }
    /// Chooses the platform for native text-editing and focus shortcuts
    /// (Flutter's `defaultTargetPlatform`): Option for words and Command for
    /// lines on macOS and iOS, Control for words elsewhere. Defaults to the
    /// platform this build targets.
    pub fn set_text_shortcut_platform(&mut self, platform: TextShortcutPlatform) {
        let target = match platform {
            TextShortcutPlatform::Android => TargetPlatform::Android,
            TextShortcutPlatform::Ios => TargetPlatform::Ios,
            TextShortcutPlatform::Linux => TargetPlatform::Linux,
            TextShortcutPlatform::MacOs => TargetPlatform::MacOs,
            TextShortcutPlatform::Windows => TargetPlatform::Windows,
        };
        self.configure_text_platform(platform, target);
    }

    /// Configures native editor shortcuts and history for the target OS.
    /// Fuchsia shares Android's chords, but only Android adds composing text
    /// to undo history. Previously committed history is not rewritten.
    pub fn set_text_target_platform(&mut self, platform: TargetPlatform) {
        self.configure_text_platform(
            TextShortcutPlatform::for_target_platform(platform),
            platform,
        );
    }

    /// Reports the host's password-echo preference, which is on until a host
    /// turns it off. Only a focused mobile field shows a character briefly.
    ///
    /// Turning it off hides a character that is already shown on the next
    /// cursor tick, or on the next change of the field if that comes first.
    pub fn set_briefly_show_password(&mut self, allowed: bool) {
        if self.briefly_show_password == allowed {
            return;
        }
        self.briefly_show_password = allowed;
        if !allowed && let Some(editor) = self.focused {
            let now = self.input_now();
            if let Some(deadline) = self.tree.text_field_password_deadline(editor) {
                let left = deadline.saturating_duration_since(now);
                // The cursor ticks since the character was typed, and the
                // last tick is the one that ends the echo by itself.
                let ticks = left.as_nanos().saturating_sub(1) / PASSWORD_ECHO_TICK.as_nanos();
                let later = PASSWORD_ECHO_TICK * u32::try_from(ticks).unwrap_or(0);
                let next = deadline.checked_sub(later).unwrap_or(now);
                self.tree.shorten_text_field_password_echo(editor, next);
            }
        }
    }

    fn retire_focused_password_echo(&mut self) {
        if let Some(editor) = self.focused {
            self.frame_requested |= self.tree.set_text_field_password_echo(editor, None);
        }
    }

    fn password_echo_allowed(&self) -> bool {
        self.briefly_show_password
            && matches!(
                self.lifecycle,
                ApplicationLifecycle::Starting | ApplicationLifecycle::Active
            )
            && matches!(
                self.text_target_platform,
                TargetPlatform::Android | TargetPlatform::Ios | TargetPlatform::Fuchsia
            )
    }

    pub(crate) fn supports_native_handwriting_placeholder(&self) -> bool {
        !cfg!(target_arch = "wasm32") && self.text_target_platform == TargetPlatform::Ios
    }

    fn configure_text_platform(&mut self, shortcuts: TextShortcutPlatform, target: TargetPlatform) {
        use incular_platform::autofill::AutofillKeyboardPlatform;
        if self.text_target_platform != target {
            self.retire_focused_password_echo();
        }
        self.text_shortcut_platform = shortcuts;
        self.text_target_platform = target;
        self.frame_requested |= self.tree.set_editable_target_platform(target);
        let android_history = target == TargetPlatform::Android;
        let keyboard_platform = if !cfg!(target_arch = "wasm32")
            && matches!(
                shortcuts,
                TextShortcutPlatform::Ios | TextShortcutPlatform::MacOs
            ) {
            AutofillKeyboardPlatform::Apple
        } else {
            AutofillKeyboardPlatform::Other
        };
        self.frame_requested |= self.tree.set_text_keyboard_platform(keyboard_platform);
        if self.text_history_keeps_composing_edits != android_history {
            self.text_history_keeps_composing_edits = android_history;
            for history in self.text_histories.values() {
                history.set_android_composition_history(android_history);
            }
        }
        self.tree
            .set_focus_semantic_actions_enabled(shortcuts != TextShortcutPlatform::Ios);
        self.sync_focused_selection_lease();
    }

    /// Overrides the initial focus-ring guess for this UI thread before
    /// real input. Desktop targets start traditional; mobile starts touch
    /// unless a mouse is present.
    pub fn set_focus_highlight_platform_default(platform: TargetPlatform) {
        let mode = if platform.is_desktop() {
            FocusHighlightMode::Traditional
        } else {
            FocusHighlightMode::Touch
        };
        FocusHighlightManager::new().set_platform_default_mode(mode);
    }

    /// The platform whose text-editing shortcuts are active.
    #[must_use]
    pub fn text_shortcut_platform(&self) -> TextShortcutPlatform {
        self.text_shortcut_platform
    }

    pub fn set_clipboard(&mut self, clipboard: Box<dyn Clipboard>) {
        self.pending_editor_paste = None;
        self.clipboard = clipboard;
        self.invalidate_semantic_clipboard();
    }
    /// Returns the capabilities of the clipboard backend currently installed
    /// for this retained window.
    #[must_use]
    pub fn clipboard_capabilities(&self) -> ClipboardCapabilities {
        self.clipboard.capabilities()
    }
    /// Reads rich clipboard data without collapsing it to plain text.
    pub fn read_clipboard(
        &mut self,
        request: TransferReadRequest,
    ) -> Result<DataTransfer, ClipboardError> {
        self.clipboard.read(request)
    }
    /// Writes one rich clipboard transfer. The report distinguishes formats
    /// written atomically by the backend from representations it skipped.
    pub fn write_clipboard(
        &mut self,
        transfer: DataTransfer,
    ) -> Result<ClipboardWriteReport, ClipboardError> {
        let result = self.clipboard.write(transfer);
        self.invalidate_semantic_clipboard();
        result
    }
    pub fn set_clipboard_text(&mut self, text: impl Into<String>) {
        self.clipboard.set_text(text.into());
        self.invalidate_semantic_clipboard();
    }
    /// Routes platform-owned transfer data through external drop targets. This
    /// path is intentionally independent of the local typed gesture arena.
    #[must_use]
    pub fn handle_external_drag(&mut self, event: ExternalDragEvent) -> ExternalDragResponse {
        let response = self.tree.dispatch_external_drag(event);
        self.frame_requested = true;
        response
    }
    /// Processes a normalized platform event without exposing native window or
    /// event-loop types to the runtime API.
    pub fn handle_platform_event(&mut self, event: PlatformEvent) -> Option<EventTarget> {
        match event {
            PlatformEvent::Input(input) => self.handle_input(input),
            PlatformEvent::KeyboardInput { event, source } => {
                self.dispatch_keyboard_event_from(event, source);
                None
            }
            PlatformEvent::InputAt {
                input,
                time,
                embedder_id,
            } => {
                self.input_embedder_id = embedder_id;
                let target = self.handle_input_at(input, time);
                self.input_embedder_id = 0;
                target
            }
            // Relative motion has no pointer position; the Application
            // delivers it directly to its window-identified listener.
            PlatformEvent::RelativeMouseMotion(_) => None,
            PlatformEvent::HoverDevice(event) => {
                self.handle_hover_device_event(event);
                None
            }
            PlatformEvent::TextInputAction(action) => {
                self.handle_text_input_action(action);
                None
            }
            PlatformEvent::TextEditingState(state) => {
                self.handle_text_editing_state(state);
                None
            }
            PlatformEvent::TextEditingStateForClient { client, state } => {
                if self.active_flutter_editable_client() == Some(client) {
                    self.handle_text_editing_state(state);
                }
                None
            }
            PlatformEvent::TextInputActionForClient { client, action } => {
                if self.active_flutter_editable_client() == Some(client) {
                    self.handle_text_input_action(action);
                }
                None
            }
            PlatformEvent::TextInputForClient { client, input } => {
                // Key dispatch may settle pending focus. Settle it before
                // checking the client so it cannot retarget an old event.
                self.adopt_external_focus_change();
                if self.active_flutter_editable_client() == Some(client)
                    && matches!(&input, InputEvent::Ime(_) | InputEvent::Key(_))
                {
                    self.handle_input(input)
                } else {
                    None
                }
            }
            PlatformEvent::TextInputConnectionClosed(client) => {
                self.text_input_connection_closed(client);
                None
            }
            PlatformEvent::PlatformView(event) => {
                self.handle_platform_view_event(event);
                None
            }
            PlatformEvent::RequestExistingTextInputState => {
                if self.text_input_client.is_some() {
                    self.sync_text_input_client_for_host(true);
                }
                None
            }
            PlatformEvent::Metrics(metrics) => {
                self.update_window_metrics(metrics);
                None
            }
            PlatformEvent::Environment(environment) => {
                self.set_environment(environment);
                None
            }
            PlatformEvent::Lifecycle(lifecycle) => {
                self.handle_platform_lifecycle(lifecycle);
                None
            }
            PlatformEvent::ExternalDrag(event) => {
                let _ = self.handle_external_drag(event);
                None
            }
            PlatformEvent::Undo(direction) => {
                self.handle_platform_undo(direction);
                None
            }
            PlatformEvent::BackGesture(event) => {
                self.handle_back_gesture(event);
                None
            }
            PlatformEvent::CloseRequested => {
                self.shutdown();
                None
            }
        }
    }
    /// Applies the authoritative logical/physical conversion supplied by the
    /// platform metrics owner. Existing environment values such as locale are
    /// preserved while size and scale change together.
    pub fn update_window_metrics(&mut self, metrics: WindowMetrics) -> bool {
        let mut environment = self.environment();
        environment.viewport = metrics.logical_size();
        environment.physical_width = metrics.physical_size.width;
        environment.physical_height = metrics.physical_size.height;
        environment.scale_factor = metrics.scale_factor;
        let changed = self.set_environment(environment);
        if changed {
            // Constraints and physical presentation belong to the view, even
            // when no widget depends on the ambient metrics.
            self.request_frame();
        }
        changed
    }
    pub fn register_builder(
        &mut self,
        id: ElementId,
        builder: impl FnMut() -> Widget + 'static,
    ) -> Result<(), TreeError> {
        self.register_builder_without_rebuild(id, builder)?;
        self.rebuild_from_builder(id)
    }
    pub(crate) fn register_builder_without_rebuild(
        &mut self,
        id: ElementId,
        builder: impl FnMut() -> Widget + 'static,
    ) -> Result<(), TreeError> {
        if !self.tree.element_exists(id) {
            return Err(TreeError::MissingElement(id));
        }
        #[cfg(debug_assertions)]
        if self.builders.contains_key(&id) {
            self.reactive
                .borrow_mut()
                .build_warnings
                .forget_registered(id);
        }
        self.builders.insert(id, Box::new(builder));
        Ok(())
    }
    pub(crate) fn install_initial_dependencies(
        &mut self,
        id: ElementId,
        initial_dependencies: Rc<RefCell<InitialBuildDependencies>>,
    ) {
        let initial_dependencies = std::mem::take(&mut *initial_dependencies.borrow_mut());
        let queue = self.reactive.clone();
        #[cfg(debug_assertions)]
        queue.borrow_mut().build_warnings.bind_root(id);
        let root = queue.borrow().root;
        let queue_weak = Rc::downgrade(&queue);
        let signals = initial_dependencies.signals;
        for dependency in &signals {
            let tracked = crate::reactive::subscribe_element(
                dependency.clone(),
                root,
                id,
                queue_weak.clone(),
            );
            queue.borrow_mut().record(id, tracked);
        }
        for scope in initial_dependencies.focus_scopes {
            install_focus_scope_watch(&queue, id, &scope);
        }
        // A memo only the first build held ends here. It hands what it read
        // to the root, as it would at the end of a later build.
        #[cfg(debug_assertions)]
        let _build_scope = BuildScopeGuard::enter_cleanup(self.builder_scope(id));
        #[cfg(not(debug_assertions))]
        let _build_scope = BuildScopeGuard::enter(self.builder_scope(id));
        drop(signals);
    }
    /// Gives later builds the runtime's current window.
    pub(crate) fn rebind_builders(&mut self) {
        self.binding =
            ReactiveBinding::new(&self.reactive, self.spawner(), self.window_scope.clone());
        self.tree.install_build_host(self.binding.clone());
    }
    fn builder_scope(&self, id: ElementId) -> BuildScope {
        let binding = match self.owner_scopes.get(&id) {
            Some(scope) => ReactiveBinding::new(&self.reactive, self.spawner(), scope.clone()),
            None => self.binding.clone(),
        };
        BuildScope {
            element: Some(id),
            binding,
            initial_dependencies: None,
        }
    }
    /// Queues a new configuration for a mounted element of the same type.
    /// Update the parent instead when replacing one widget type with another.
    pub fn schedule_update(&mut self, id: ElementId, widget: Widget) -> Result<(), TreeError> {
        self.tree.validate_retained_update(id, &widget)?;
        #[cfg(feature = "devtools")]
        self.tree
            .note_invalidation(id, InvalidationCause::WidgetConfigurationChanged);
        self.tree.mark_build(id)?;
        let mut widget = widget;
        self.prepare_widget(&mut widget);
        if self.pending.insert(id, widget).is_none() {
            self.order.push_back(id);
        }
        self.frame_requested = true;
        Ok(())
    }
    /// Whether state changed that the last frame does not show yet. Unlike
    /// [`Self::frame_requested`] this leaves out animations that only go on.
    #[must_use]
    pub fn has_unshown_changes(&self) -> bool {
        self.reactive.borrow().has_work() || self.tree.has_dirty_dependencies()
    }

    #[must_use]
    pub fn frame_requested(&self) -> bool {
        if self.warm_up_frame.is_some() {
            return true;
        }
        // A warm-up owned elsewhere on the UI thread must complete before
        // this runtime can admit a redraw. Keep demand, but do not make
        // a native host spin requesting the same blocked event.
        if incular_animation::scheduler::warm_up_frame_pending() {
            return false;
        }
        if !self.flutter_lifecycle_allows_frames() {
            return self.first_frame.has_warm_up_request()
                || incular_animation::scheduler::has_forced_frame_request();
        }
        self.frame_requested
            || self
                .mounted_system_context_menu
                .as_ref()
                .is_some_and(|menu| menu.needs_frame())
            || (self.window_id.is_none() && !self.pending_platform_menu_intents.borrow().is_empty())
            || self.first_frame.has_warm_up_request()
            || self.semantics_enabled() != self.tree.semantics_enabled()
            || self.reactive.borrow().has_work()
            || self.tree.has_dirty_dependencies()
            || self.tree.has_pending_application_fonts()
            || self.tree.has_pending_system_fonts()
            || self.tree.has_pending_scroll_animations()
            || self
                .tree
                .has_running_slot_animations(incular_core::time::now())
            || self.tree.has_pending_sliver_updates()
            || self.tree.has_unpainted_editable_scroll()
            || self.tree.has_pending_preview_error_cards()
            || self
                .next_frame_deadline()
                .is_some_and(|deadline| deadline <= incular_core::time::now())
            || incular_animation::scheduler::has_scheduled_frame()
            || self.route_frame_outlets.iter().any(|entry| {
                entry.upgrade().is_some_and(|outlet| {
                    outlet
                        .try_borrow()
                        .is_ok_and(|outlet| outlet.requests_navigation_frame(self))
                })
            })
            || (self.lifecycle != ApplicationLifecycle::Suspended
                && incular_animation::scheduler::has_ready_scheduled_task())
    }
    /// Keeps focused carets steadily visible for reproducible display tests.
    ///
    /// Unlike Flutter's process-wide debug flag, this setting is scoped to
    /// this runtime so one window or test fixture cannot affect another.
    pub fn set_debug_deterministic_cursor(&mut self, enabled: bool) {
        if self.debug_deterministic_cursor != enabled {
            self.debug_deterministic_cursor = enabled;
            self.request_frame();
        }
    }

    /// Earliest deadline that needs a frame but does not need continuous
    /// redraws while waiting. Hosts can sleep until this instant.
    #[must_use]
    pub fn next_frame_deadline(&self) -> Option<Instant> {
        if !self.flutter_lifecycle_allows_frames() {
            return None;
        }
        self.undo_groups
            .next_deadline()
            .into_iter()
            .chain(self.touch_resampling.deadline)
            .chain(self.cursor_blink_deadline)
            .chain(self.scrollbar_fade_deadline)
            .chain(
                self.focused
                    .and_then(|editor| self.tree.text_field_password_deadline(editor)),
            )
            .chain(incular_animation::scheduler::next_scheduled_frame_deadline())
            .min()
    }

    #[must_use]
    pub fn handle_input(&mut self, event: InputEvent) -> Option<EventTarget> {
        self.tree.set_diagnostic_input_trigger(None, &event);
        self.handle_input_timed(event)
    }

    /// Handles `event` as if it arrived at `at`: velocity tracking and
    /// gesture timing see `at` instead of the wall clock. Frame-by-frame
    /// parity tests stamp input with the frame clock, and mobile hosts stamp
    /// touch samples with the time the platform recorded them.
    pub fn handle_input_at(&mut self, event: InputEvent, at: Instant) -> Option<EventTarget> {
        self.input_clock = Some(at);
        let target = self.handle_input(event);
        self.input_clock = None;
        target
    }

    /// Enables touch resampling with Flutter's default 38 ms delay, or
    /// disables it and drains any queued raw input immediately.
    pub fn set_touch_resampling_enabled(&mut self, enabled: bool) {
        let delay = enabled.then_some(
            self.touch_resampling
                .preferred_delay
                .unwrap_or(touch_resampling::DEFAULT_DELAY),
        );
        self.set_touch_resampling_delay(delay);
    }

    /// Sets how far before a frame's clock time to sample touch positions.
    /// `None` or zero leaves touch input immediate. Mouse, stylus and
    /// pointer signals always bypass this touch-only path.
    pub fn set_touch_resampling_delay(&mut self, delay: Option<Duration>) {
        self.touch_resampling.delay = delay.filter(|value| !value.is_zero());
        if let Some(delay) = self.touch_resampling.delay {
            self.touch_resampling.preferred_delay = Some(delay);
        } else {
            self.touch_resampling.stop();
            self.dispatch_sampled_touch();
        }
    }

    #[must_use]
    pub fn touch_resampling_delay(&self) -> Option<Duration> {
        self.touch_resampling.delay
    }

    /// Services a due touch sampling deadline without drawing a frame. An
    /// embedder can call this with its event-loop clock at `next_frame_deadline`.
    /// Late calls use the most recent sampling tick, not the unaligned time.
    pub fn poll_touch_resampling_at(&mut self, now: Instant) -> bool {
        let Some(tick) = self.touch_resampling.due_tick(now) else {
            return false;
        };
        self.touch_resampling.sample(tick);
        self.dispatch_sampled_touch();
        true
    }

    fn enqueue_touch_sample(&mut self, event: RawPointerEvent) -> bool {
        if !self.touch_resampling.enqueue(event) {
            return false;
        }
        if self.touch_resampling.deadline.is_none() {
            self.request_frame();
        }
        true
    }

    fn dispatch_sampled_touch(&mut self) {
        if self.touch_resampling.ready.is_empty() {
            return;
        }
        let mut ready = std::mem::take(&mut self.touch_resampling.ready);
        for event in ready.drain(..) {
            let _ = self.dispatch_raw_pointer_immediately(event, false);
        }
        self.touch_resampling.ready = ready;
    }

    /// Dispatches a complete pointer sample, or queues opted-in touch input.
    /// The raw timestamp and metadata remain available to the input path.
    pub fn handle_raw_pointer_event(&mut self, event: RawPointerEvent) -> Option<EventTarget> {
        if self.enqueue_touch_sample(event) {
            return None;
        }
        self.dispatch_raw_pointer_immediately(event, false)
    }

    /// Answers a native host's platform-view hit test in this view's
    /// logical coordinates, without dispatching any gesture or signal.
    #[must_use]
    pub fn hit_test_contains_platform_view(&self, point: Offset) -> bool {
        self.tree.hit_test_contains_platform_view(point)
    }

    /// Global pointer routes for this retained view, shared with its mounted
    /// listeners and recognizers. Device add/remove traverse this table only.
    #[must_use]
    pub fn pointer_router(&self) -> PointerRouter {
        self.tree.pointer_router()
    }

    /// Converts a host packet for this runtime's view and routes each
    /// supported record through the retained input path. Inputs addressed
    /// to any other view are ignored. Native adapters that already supply
    /// logical events should continue to use the ordinary input methods.
    pub fn handle_pointer_data_packet(
        &mut self,
        view_id: u64,
        device_pixel_ratio: f64,
        records: impl IntoIterator<Item = PointerData>,
    ) {
        let _ =
            self.handle_pointer_data_packet_checked(view_id, device_pixel_ratio, records, |_| {
                Ok::<_, std::convert::Infallible>(())
            });
    }

    /// Dispatch a packet with a fallible host handler ahead of retained input.
    /// A failed sample is reported with its identity and does not reach widgets.
    /// The remaining samples stay in arrival order for the next packet pump.
    /// During a warm-up build, host validation still happens at ingress;
    /// accepted samples wait to hit-test and dispatch until the rebuilt frame.
    #[expect(
        clippy::result_large_err,
        reason = "the error hands the rejected event back by value, once per packet"
    )]
    pub fn handle_pointer_data_packet_checked<E>(
        &mut self,
        view_id: u64,
        device_pixel_ratio: f64,
        records: impl IntoIterator<Item = PointerData>,
        mut before_event: impl FnMut(&ConvertedPointerEvent) -> Result<(), E>,
    ) -> Result<(), PointerPacketDispatchError<E>> {
        if self.lifecycle == ApplicationLifecycle::Terminated {
            return Ok(());
        }
        let mut converted = PointerEventConverter::expand(records, |id| {
            (id == view_id).then_some(device_pixel_ratio)
        });
        self.flush_pointer_packet_cancellations();
        while let Some(event) = self
            .deferred_packet_events
            .pop_front()
            .or_else(|| converted.next())
        {
            if let Err(cause) = before_event(&event) {
                self.deferred_packet_events.extend(converted);
                return Err(PointerPacketDispatchError { cause, event });
            }
            if self.warm_up_packet_lock {
                self.warm_up_packets
                    .push_back(WarmUpPacketInput::Event(event));
                self.flush_pointer_packet_cancellations();
            } else {
                self.handle_converted_pointer_event(event);
                self.flush_pointer_packet_cancellations();
            }
        }
        Ok(())
    }

    fn replay_warm_up_packets(&mut self) {
        if !self.warm_up_packet_lock {
            return;
        }
        // A caller can ask to cancel between the last submitted packet
        // and the draw; record that request at the end, while still locked.
        self.flush_pointer_packet_cancellations();
        self.warm_up_packet_lock = false;
        while let Some(input) = self.warm_up_packets.pop_front() {
            match input {
                WarmUpPacketInput::Event(event) => self.handle_converted_pointer_event(event),
                WarmUpPacketInput::Cancel(key) => self.cancel_packet_contact(key),
            }
            self.flush_pointer_packet_cancellations();
        }
    }

    /// A handle suitable for capture by a listener or recognizer. Drivers
    /// should flush after an out-of-band cancellation at their next input
    /// microtask; packet dispatch automatically flushes between its records.
    pub fn pointer_packet_cancellation(&mut self) -> PointerPacketCancellation {
        let queue = self.pending_packet_cancels.get_or_insert_with(Rc::default);
        PointerPacketCancellation {
            queue: Rc::downgrade(queue),
        }
    }

    /// Dispatch queued cancellations at a host input checkpoint. Requests
    /// for a contact that has already ended are ignored.
    pub fn flush_pointer_packet_cancellations(&mut self) {
        while let Some(key) = self
            .pending_packet_cancels
            .as_ref()
            .and_then(|queue| queue.borrow_mut().pop())
        {
            if self.warm_up_packet_lock {
                self.warm_up_packets
                    .push_back(WarmUpPacketInput::Cancel(key));
            } else {
                self.cancel_packet_contact(key);
            }
        }
    }

    fn cancel_packet_contact(&mut self, key: PacketContactKey) {
        let Some(previous) = self.packet_contacts.get(&key).copied() else {
            return;
        };
        let cancel = RawPointerEvent::new(
            previous.pointer,
            previous.device,
            previous.kind,
            0,
            previous.position,
            PointerPhase::Cancel,
            previous.time,
        );
        self.dispatch_packet_contact(cancel);
    }

    fn handle_converted_pointer_event(&mut self, input: ConvertedPointerEvent) {
        match input.kind {
            ConvertedPointerKind::Contact { event, .. } => self.dispatch_packet_contact(event),
            ConvertedPointerKind::Scroll(event) => {
                let started = Instant::now();
                let diagnostic = InputEvent::ScrollAt {
                    position: event.position,
                    delta: event.scroll_delta,
                };
                self.tree.set_diagnostic_input_trigger(None, &diagnostic);
                self.undo_groups.advance_to(event.time);
                self.frame_requested |= self.tree.scroll_signal_with_keyboard(
                    event,
                    &self.hardware_keyboard,
                    self.keyboard_modifiers.shift(),
                );
                self.settle_drag_keyboard_dismissal();
                self.pending_event_processing_us = self
                    .pending_event_processing_us
                    .saturating_add(us_since_instant(started));
            }
            ConvertedPointerKind::PanZoom { event, pan_delta } => {
                let traced_at = Instant::now();
                self.undo_groups.advance_to(event.time);
                let window = self.gesture_window();
                let target =
                    self.tree
                        .dispatch_pointer_pan_zoom_with_delta(window, event, Some(pan_delta));
                self.frame_requested |= target.is_some();
                self.pending_event_processing_us = self
                    .pending_event_processing_us
                    .saturating_add(us_since_instant(traced_at));
            }
            ConvertedPointerKind::Scale { event, scale } => {
                let started = Instant::now();
                self.undo_groups.advance_to(event.time);
                self.frame_requested |= self.tree.scale_signal_at(event, scale);
                self.pending_event_processing_us = self
                    .pending_event_processing_us
                    .saturating_add(us_since_instant(started));
            }
            ConvertedPointerKind::ScrollInertiaCancel(event) => {
                self.cancel_scroll_inertia_at(event.position);
            }
        }
    }

    pub(crate) fn cancel_scroll_inertia_at(&mut self, position: Offset) {
        self.frame_requested |= self.tree.cancel_pointer_scroll_inertia_at(position);
    }

    fn dispatch_packet_contact(&mut self, mut event: RawPointerEvent) {
        let key = (event.device, event.pointer);
        match event.phase {
            PointerPhase::Down => {
                let previous = self.packet_contacts.get(&key).map_or(0, |old| old.buttons);
                let pressed = event.buttons & !previous;
                event.button = (pressed.count_ones() == 1).then_some(pressed);
                self.packet_contacts.insert(key, event);
            }
            PointerPhase::Up => {
                let Some(previous) = self.packet_contacts.remove(&key) else {
                    return;
                };
                let released = previous.buttons & !event.buttons;
                event.button = (released.count_ones() == 1).then_some(released);
                if event.buttons != 0 {
                    self.packet_contacts.insert(key, event);
                }
            }
            PointerPhase::Cancel => {
                if self.packet_contacts.remove(&key).is_none() {
                    return;
                }
            }
            PointerPhase::Move if event.down => {
                let Some(previous) = self.packet_contacts.get_mut(&key) else {
                    return;
                };
                // Button motion may cause a gesture to withdraw, but the
                // last transition mask still identifies which button lifts.
                previous.position = event.position;
                previous.time = event.time;
            }
            _ => {}
        }
        if !self.enqueue_touch_sample(event) {
            let _ = self.dispatch_raw_pointer_immediately(event, true);
        }
    }

    fn dispatch_raw_pointer_immediately(
        &mut self,
        event: RawPointerEvent,
        measured_delta: bool,
    ) -> Option<EventTarget> {
        let traced_at = incular_core::time::Instant::now();
        let diagnostic = InputEvent::PointerWithMetadata {
            pointer: event.pointer,
            device: event.device,
            kind: event.kind,
            buttons: event.buttons,
            button: event.button,
            sample: event.sample,
            phase: event.phase,
            position: event.position,
        };
        self.tree
            .set_diagnostic_input_trigger(event.synthesized.then_some("synthesized"), &diagnostic);
        let previous_clock = self.input_clock.replace(event.time);
        let result = self.handle_pointer_input(event, true, measured_delta);
        self.dispatch_semantics_debugger_actions();
        self.settle_drag_keyboard_dismissal();
        self.input_clock = previous_clock;
        self.pending_event_processing_us = self
            .pending_event_processing_us
            .saturating_add(us_since_instant(traced_at));
        result
    }

    fn input_now(&self) -> Instant {
        self.input_clock.unwrap_or_else(incular_core::time::now)
    }

    pub(crate) fn handle_input_with_trigger(
        &mut self,
        event: InputEvent,
        trigger: impl Into<String>,
    ) -> Option<EventTarget> {
        self.tree.set_diagnostic_trigger(trigger);
        self.handle_input_timed(event)
    }

    pub(crate) fn handle_input_timed(&mut self, event: InputEvent) -> Option<EventTarget> {
        let started = incular_core::time::Instant::now();
        self.undo_groups.advance_to(self.input_now());
        let target = self.handle_input_inner(event);
        self.dispatch_semantics_debugger_actions();
        self.settle_drag_keyboard_dismissal();
        self.pending_event_processing_us = self
            .pending_event_processing_us
            .saturating_add(us_since_instant(started));
        target
    }

    fn settle_drag_keyboard_dismissal(&mut self) {
        let focused = self.focused;
        if !self.tree.take_drag_keyboard_dismissal(focused) {
            return;
        }
        if let Some(node) = focused.and_then(|id| self.tree.focus_node_at(id)) {
            node.unfocus();
            self.adopt_external_focus_change();
        }
        if self.focused == focused {
            self.set_focus(None);
        }
    }

    /// Associates subsequent frame work with a higher-level command such as a
    /// semantic simulation click. The trigger survives the input callback so
    /// deferred build/layout failures retain their original cause.
    pub fn set_diagnostic_trigger(&self, trigger: impl Into<String>) {
        self.tree.set_diagnostic_trigger(trigger);
    }
    /// Whether the app used the last key press from [`Self::handle_input`].
    ///
    /// Flutter's engines give a key to the text input only if the framework
    /// left it alone. A host whose key press also carries text, such as the
    /// character of a Ctrl+Alt shortcut on Windows, asks before typing it.
    #[doc(hidden)]
    #[must_use]
    pub const fn key_press_handled(&self) -> bool {
        self.key_press_handled
    }
    /// The retained tree's window key for gesture arenas and hover state.
    fn gesture_window(&self) -> u64 {
        self.window_id.map_or(0, |window| {
            (u64::from(window.index()) << 32) | u64::from(window.generation())
        })
    }
    /// Handles events other than ordinary pointer samples.
    fn handle_non_pointer_input(&mut self, event: InputEvent) -> Option<EventTarget> {
        match event {
            InputEvent::Scroll { delta } => {
                let position = self
                    .hover_devices
                    .latest()
                    .map_or(self.last_pointer, |event| event.position);
                self.handle_wheel(position, delta);
            }
            InputEvent::ScrollAt { position, delta } => self.handle_wheel(position, delta),
            InputEvent::PointerScroll(scroll) => self.handle_pointer_scroll(scroll),
            InputEvent::Key(key) => {
                let down = key.state.is_down();
                self.key_press_handled = self.dispatch_keyboard_event(key) && down;
            }
            InputEvent::Text(text) => self.insert_text(&text),
            InputEvent::Ime(ime) => self.handle_ime(ime),
            InputEvent::PointerPanZoom(event) => {
                let gesture_window = self.gesture_window();
                if let Some(element) = self
                    .tree
                    .dispatch_pointer_pan_zoom_in_window(gesture_window, event)
                {
                    self.frame_requested = true;
                    return Some(EventTarget {
                        element,
                        action: None,
                    });
                }
            }
            InputEvent::TrackpadGesture(gesture) => {
                // Aggregate gestures do not carry a focal position in
                // Winit. Use only a genuine cursor position already
                // observed for this window; never invent a touch point.
                let gesture_window = self.gesture_window();
                if let Some(sample) = self.hover_devices.latest()
                    && let Some(element) = self.tree.dispatch_trackpad_gesture_in_window(
                        gesture_window,
                        sample.position,
                        gesture,
                    )
                {
                    self.frame_requested = true;
                    return Some(EventTarget {
                        element,
                        action: None,
                    });
                }
            }
            InputEvent::WindowResized { .. } => {}
            InputEvent::Pointer { .. }
            | InputEvent::PointerWithId { .. }
            | InputEvent::PointerWithMetadata { .. } => {
                unreachable!("pointer events are handled by handle_input_inner")
            }
        }
        None
    }

    fn handle_wheel(&mut self, position: Offset, delta: Offset) {
        self.handle_pointer_scroll(incular_core::PointerScrollEvent::new(
            position,
            delta,
            PointerDeviceKind::Mouse,
        ));
    }

    fn handle_pointer_scroll(&mut self, scroll: incular_core::PointerScrollEvent) {
        if !scroll.is_valid() {
            return;
        }
        let event = RawPointerEvent::scroll(
            0,
            scroll.device,
            scroll.kind,
            scroll.position,
            if scroll.scale.is_some() {
                Offset::ZERO
            } else {
                scroll.delta
            },
            incular_core::time::now(),
        );
        if let Some(scale) = scroll.scale {
            self.frame_requested |= self.tree.scale_signal_at(event, scale);
        } else {
            self.frame_requested |= self.tree.scroll_signal_with_keyboard(
                event,
                &self.hardware_keyboard,
                scroll
                    .modifiers
                    .map_or(self.keyboard_modifiers.shift(), |m| m.shift()),
            );
        }
    }

    /// Handles a wheel sample from a host that can perform a default scroll
    /// when none of the retained listeners or viewports claims the event.
    pub fn handle_wheel_with_platform_response(
        &mut self,
        position: Offset,
        delta: Offset,
        respond: impl FnOnce(bool),
    ) -> bool {
        let activity = self.tree.scroll_at_with_platform_response(
            position,
            delta,
            self.keyboard_modifiers.shift(),
            respond,
        );
        self.frame_requested |= activity;
        activity
    }

    /// Delivers a discrete host scroll signal, invoking `respond` exactly
    /// once with whether the host may apply its default action. Only a
    /// claiming listener or scroll position suppresses that action.
    pub fn handle_pointer_scroll_with_platform_response(
        &mut self,
        event: RawPointerEvent,
        respond: impl FnOnce(bool),
    ) -> bool {
        let activity = self.tree.scroll_signal_with_keyboard_and_response(
            event,
            &self.hardware_keyboard,
            self.keyboard_modifiers.shift(),
            respond,
        );
        self.frame_requested |= activity;
        activity
    }

    fn handle_input_inner(&mut self, event: InputEvent) -> Option<EventTarget> {
        let (pointer, device, kind, buttons, button, sample, phase, position, metadata_rich) =
            match event {
                InputEvent::Pointer { phase, position } => (
                    0,
                    0,
                    PointerDeviceKind::Mouse,
                    0,
                    None,
                    PointerSampleMetadata::default(),
                    phase,
                    position,
                    false,
                ),
                InputEvent::PointerWithId {
                    pointer,
                    phase,
                    position,
                } => (
                    pointer,
                    0,
                    PointerDeviceKind::Mouse,
                    0,
                    None,
                    PointerSampleMetadata::default(),
                    phase,
                    position,
                    false,
                ),
                InputEvent::PointerWithMetadata {
                    pointer,
                    device,
                    kind,
                    buttons,
                    button,
                    sample,
                    phase,
                    position,
                } => (
                    pointer, device, kind, buttons, button, sample, phase, position, true,
                ),
                other => return self.handle_non_pointer_input(other),
            };
        let raw_event = RawPointerEvent::new(
            pointer,
            device,
            kind,
            buttons,
            position,
            phase,
            self.input_now(),
        )
        .with_button(button)
        .with_embedder_id(self.input_embedder_id)
        .with_sample(sample);
        if self.enqueue_touch_sample(raw_event) {
            return None;
        }
        self.handle_pointer_input(raw_event, metadata_rich, false)
    }

    fn handle_hover_device_event(&mut self, event: HoverDeviceEvent) {
        if !kind_supports_hover(event.kind)
            || !event.position.x.is_finite()
            || !event.position.y.is_finite()
        {
            return;
        }
        let window = self.gesture_window();
        let phase = match event.change {
            HoverDeviceChange::Added => PointerPhase::Move,
            HoverDeviceChange::Removed => PointerPhase::Exit,
        };
        let raw = RawPointerEvent::new(
            event.pointer,
            event.device,
            event.kind,
            0,
            event.position,
            phase,
            self.input_now(),
        );
        if self
            .hover_press_hit
            .as_ref()
            .is_some_and(|press| press.owns(window, raw))
        {
            self.hover_press_hit = None;
        }
        match event.change {
            HoverDeviceChange::Added => {
                self.last_pointer = event.position;
                self.hover_devices.record(raw);
                let hit = self.tree.pointer_hit_test(event.position);
                self.tree.add_positioned_hover_device(window, raw, &hit);
                self.update_mouse_cursor(raw, &hit);
                if self.legacy_pointer.is_none() {
                    self.frame_requested |= self.tree.explicit_scrollbar_hover_with_hit(
                        event.position,
                        event.kind,
                        &hit,
                    );
                    let target = self.button_target(&hit);
                    self.set_hover(target.map(|(element, _)| element));
                }
            }
            HoverDeviceChange::Removed => {
                let was_primary = self.hover_devices.remove(raw);
                let _ = self.tree.dispatch_raw_pointer_with_hit(
                    window,
                    raw,
                    &PointerHitTest::default(),
                );
                if was_primary {
                    self.refresh_primary_button_hover();
                    self.frame_requested |= self
                        .tree
                        .scrollbar_pointer(PointerPhase::Exit, event.position);
                }
            }
        }
        if event.kind == PointerDeviceKind::Mouse {
            self.sync_initial_focus_highlight_mouse();
        }
        self.hover_devices.notify_connection_change();
    }

    fn sync_initial_focus_highlight_mouse(&self) {
        FocusHighlightManager::new().set_initial_mouse_connected(
            self.hover_devices
                .iter()
                .any(|event| event.kind == PointerDeviceKind::Mouse),
        );
    }

    fn handle_pointer_input(
        &mut self,
        raw_event: RawPointerEvent,
        metadata_rich: bool,
        measured_delta: bool,
    ) -> Option<EventTarget> {
        let raw_event = raw_event.with_modifiers(raw_event.modifiers | self.keyboard_modifiers);
        self.cancel_stale_navigation_presses();
        if self.navigation_suppresses(raw_event) {
            return None;
        }
        let result = self.route_pointer_input(raw_event, metadata_rich, measured_delta);
        self.advance_navigation_press(raw_event);
        // A widget callback can push synchronously while handling this
        // sample. Other contacts must cancel before their next event.
        self.cancel_stale_navigation_presses();
        self.hover_devices.notify_connection_change();
        result
    }

    fn hit_for_pointer_event(
        &mut self,
        window: u64,
        event: RawPointerEvent,
        hover_capable: bool,
    ) -> PointerHitTest {
        let owns_press = self
            .hover_press_hit
            .as_ref()
            .is_some_and(|press| press.owns(window, event));
        match event.phase {
            PointerPhase::Enter | PointerPhase::Exit => {
                if owns_press {
                    self.hover_press_hit = None;
                }
                return PointerHitTest::default();
            }
            PointerPhase::Cancel if !hover_capable => return PointerHitTest::default(),
            PointerPhase::Cancel | PointerPhase::Up if owns_press => {
                let press = self.hover_press_hit.take().expect("matching press exists");
                if event.phase == PointerPhase::Up
                    && press.position == event.position
                    && press.revision == self.tree.hover_hit_revision()
                {
                    return press.hit;
                }
            }
            PointerPhase::Move if !hover_capable => {
                let contact = event.down || self.tree.has_raw_pointer_contact(window, event);
                let moving_selection = self.captured_selectable_text.is_some()
                    || self.text_long_press.is_some_and(|press| {
                        matches!(press.target, text_gestures::LongPressTarget::Label(_))
                    });
                if contact && !moving_selection && self.pressed_button.is_none() {
                    // Raw listeners, gestures and tap regions already route
                    // through the retained press. No hover is delivered.
                    return PointerHitTest::default();
                }
            }
            PointerPhase::Up
                if !hover_capable
                    && self.pressed_button.is_none()
                    && self.pending_mobile_text_touch.is_none()
                    && self.secondary_text_press.is_none() =>
            {
                return PointerHitTest::default();
            }
            _ => {}
        }
        let hit = self.tree.pointer_hit_test(event.position);
        if hover_capable && event.phase == PointerPhase::Down {
            self.hover_press_hit = Some(HoverPressHit {
                window,
                device: event.device,
                pointer: event.pointer,
                position: event.position,
                revision: self.tree.hover_hit_revision(),
                hit: hit.clone(),
            });
        }
        hit
    }

    fn route_pointer_input(
        &mut self,
        raw_event: RawPointerEvent,
        metadata_rich: bool,
        measured_delta: bool,
    ) -> Option<EventTarget> {
        let gesture_window = self.gesture_window();
        let RawPointerEvent {
            pointer,
            device,
            kind,
            button,
            phase,
            position,
            ..
        } = raw_event;
        let hover_capable = kind_supports_hover(kind);
        let mut departed_primary_hover = false;
        if hover_capable {
            if matches!(phase, PointerPhase::Enter | PointerPhase::Exit) {
                // A window boundary carries no new positioned hover sample.
                departed_primary_hover = self.hover_devices.remove(raw_event);
            } else {
                self.hover_devices.record(raw_event);
            }
        }
        if kind == PointerDeviceKind::Mouse {
            self.sync_initial_focus_highlight_mouse();
        } else {
            FocusHighlightManager::new().note_pointer_input(kind);
        }
        if phase != PointerPhase::Enter {
            self.last_pointer = position;
        }
        if phase == PointerPhase::Down {
            // A held press owns `kPressTimeout` and `kLongPressTimeout`
            // deadlines that fire on the frame clock, so a frame must run.
            self.frame_requested = true;
        }
        let focused_toolbar_before_down = (phase == PointerPhase::Down)
            .then_some(self.focused)
            .flatten()
            .filter(|&field| {
                self.tree
                    .text_field_toolbar_state(field)
                    .is_some_and(|menu| menu.is_showing() && !menu.is_spell_check_showing())
            });
        let text_menu_was_showing = phase == PointerPhase::Down
            && (button == Some(incular_core::SECONDARY_POINTER_BUTTON)
                || (self.text_shortcut_platform == TextShortcutPlatform::Ios
                    && matches!(kind, PointerDeviceKind::Touch | PointerDeviceKind::Unknown)))
            && self.text_menu_open_at(position);
        let selectable_tap_menu_was_showing = text_menu_was_showing
            || (phase == PointerPhase::Down
                && self.text_shortcut_platform == TextShortcutPlatform::Ios
                && kind == PointerDeviceKind::Mouse
                && button == Some(PRIMARY_POINTER_BUTTON)
                && self.text_menu_open_at(position));
        // Reuse the actual hit path, including nested route outlets, to
        // absorb only input over stale mounted navigation.
        let hit = self.hit_for_pointer_event(gesture_window, raw_event, hover_capable);
        self.tree
            .reject_unrouted_platform_view_touches(&hit, raw_event);
        let selectable_handle = if phase == PointerPhase::Down {
            self.selectable_region_handle_hit(position, kind)
                .filter(|_| !self.tree.hits_text_toolbar(&hit))
        } else {
            None
        };
        // A press on the focused field's handle is part of that field, so it
        // does not dismiss the field's toolbar.
        let on_text_handle = phase == PointerPhase::Down
            && (self.text_handle_under(position, kind).is_some() || selectable_handle.is_some());
        if phase == PointerPhase::Down {
            self.begin_navigation_press(raw_event, &hit);
        }
        if phase == PointerPhase::Down
            && !on_text_handle
            && self.tree.dismiss_transients_for_pointer(position) > 0
        {
            self.frame_requested = true;
        }
        if phase == PointerPhase::Down && (button == Some(PRIMARY_POINTER_BUTTON) || !metadata_rich)
        {
            self.clear_browser_selection_projection();
        }
        if cfg!(target_arch = "wasm32")
            && phase == PointerPhase::Down
            && !on_text_handle
            && self.lifecycle == ApplicationLifecycle::Active
            && let Some(focused) = self.focused
            && let Some(region) = self.tree.selectable_keyboard_region(focused)
            && !self
                .tree
                .selectable_text_context_menu(focused)
                .is_some_and(|menu| menu.is_showing())
            && let Some((transform, size)) = self.tree.element_geometry(region)
            && transform
                .inverse_transform_point(position)
                .is_none_or(|local| {
                    local.x < 0. || local.y < 0. || local.x >= size.width || local.y >= size.height
                })
        {
            // The browser behaves like Flutter's outside TapRegion only
            // while resumed. Native selection survives an outside contact.
            self.clear_selectable_region_selection(region);
            self.set_focus(None);
        }
        // Outside notifications observe physical down/up independently of
        // whether a different gesture recognizer later wins the contact.
        let outside_editor = match phase {
            PointerPhase::Down
                if !on_text_handle
                    && !self.tree.has_raw_pointer_contact(gesture_window, raw_event) =>
            {
                self.focused.filter(|&field| {
                    self.tree.is_text_field(field)
                        && !self.tree.preserves_editable_group_with_hit(field, &hit)
                })
            }
            PointerPhase::Up => self
                .tree
                .take_editable_outside_press(gesture_window, raw_event),
            _ => None,
        };
        let notified_text_outside = outside_editor
            .is_some_and(|field| self.tree.dispatch_editable_tap_outside(field, raw_event));
        self.frame_requested |= notified_text_outside;
        let raw_target = self.tree.dispatch_raw_pointer_with_motion_source(
            gesture_window,
            raw_event,
            &hit,
            measured_delta,
        );
        if phase == PointerPhase::Down
            && let Some(field) = outside_editor
        {
            self.tree
                .remember_editable_outside_press(gesture_window, raw_event, field);
        }
        if metadata_rich
            && self.text_secondary_pointer(
                phase,
                button,
                device,
                pointer,
                position,
                &hit,
                text_menu_was_showing,
            )
        {
            self.frame_requested = true;
        }
        if matches!(phase, PointerPhase::Enter | PointerPhase::Exit) {
            if departed_primary_hover {
                self.refresh_primary_button_hover();
                if phase == PointerPhase::Exit
                    && self.tree.scrollbar_pointer(PointerPhase::Exit, position)
                {
                    self.frame_requested = true;
                }
            }
            return None;
        }

        let primary_changed = !metadata_rich || button == Some(PRIMARY_POINTER_BUTTON);
        let stream = (device, pointer);
        let active_primary = self.legacy_pointer == Some(stream);
        let legacy_pointer = match phase {
            PointerPhase::Down if primary_changed && self.legacy_pointer.is_none() => {
                self.legacy_pointer = Some(stream);
                true
            }
            PointerPhase::Down => primary_changed && active_primary,
            PointerPhase::Move => {
                active_primary || (hover_capable && self.legacy_pointer.is_none())
            }
            PointerPhase::Up => primary_changed && active_primary,
            PointerPhase::Cancel => active_primary,
            PointerPhase::Enter | PointerPhase::Exit => false,
        };

        if legacy_pointer && matches!(phase, PointerPhase::Up | PointerPhase::Cancel) {
            self.stop_selection_edge_scroll();
            if phase == PointerPhase::Cancel {
                self.cancel_captured_mouse_selection();
            }
            if self
                .text_long_press
                .is_some_and(|press| press.word_probe.is_some() && !press.started)
            {
                // The scroll arena may consume this release before ordinary
                // text routing. A closed contact cannot later long-press.
                self.text_long_press = None;
                self.captured_selectable_text = None;
            }
        }
        if (phase != PointerPhase::Down || primary_changed)
            && let Some(element) = self.route_selectable_region_handle(raw_event, selectable_handle)
        {
            self.release_legacy_pointer(device, pointer, phase, primary_changed);
            return Some(EventTarget {
                element,
                action: None,
            });
        }
        if let Some(field) = self.route_captured_text_handle(raw_event) {
            self.release_legacy_pointer(device, pointer, phase, primary_changed);
            return Some(EventTarget {
                element: field,
                action: None,
            });
        }
        let now = self.input_now();
        if legacy_pointer
            && self.tree.explicit_scrollbar_pointer_with_hit(
                phase,
                position,
                kind,
                &hit,
                !active_primary,
                now,
            )
        {
            if hover_capable {
                self.update_mouse_cursor(raw_event, &hit);
            }
            self.cancel_pending_mobile_text_touch();
            self.frame_requested = true;
            self.release_legacy_pointer(device, pointer, phase, primary_changed);
            return None;
        }
        if hover_capable {
            self.update_mouse_cursor(raw_event, &hit);
        }

        if let Some(element) = raw_target
            && self.tree.tap_region_owns_pointer(gesture_window, raw_event)
        {
            if active_primary && phase != PointerPhase::Down {
                self.cancel_pending_mobile_text_touch();
            }
            self.frame_requested = true;
            self.release_legacy_pointer(device, pointer, phase, primary_changed);
            return Some(EventTarget {
                element,
                action: None,
            });
        }
        // A secondary or tertiary button press and its release join the gesture
        // arena too: Flutter routes them to that button's tap and long-press
        // recognizers, and their release is not a primary transition.
        let other_button_event = metadata_rich
            && matches!(phase, PointerPhase::Down | PointerPhase::Up)
            && button.is_some_and(|button| button != PRIMARY_POINTER_BUTTON);
        let ordinary_gesture_allowed = legacy_pointer
            || !metadata_rich
            || !hover_capable
            || other_button_event
            || self
                .tree
                .has_active_pointer_gesture(gesture_window, device, pointer);
        let ordinary_target = if ordinary_gesture_allowed {
            let selection_drag =
                (phase == PointerPhase::Down && legacy_pointer && kind == PointerDeviceKind::Touch)
                    .then(|| self.tree.selectable_text_for_hit(&hit))
                    .flatten()
                    .filter(|&label| {
                        self.selectable_word_drag_candidate(label, position, kind, device)
                    });
            self.tree.dispatch_pointer_gesture_raw_with_selection_drag(
                gesture_window,
                raw_event,
                &hit,
                selection_drag,
            )
        } else {
            None
        };
        self.tree
            .settle_uncontested_raw_arena(gesture_window, raw_event);
        let editor_force_target = self.apply_editor_force_selections();
        if let Some(element) = editor_force_target.or(ordinary_target) {
            self.frame_requested = true;
            if active_primary && phase != PointerPhase::Down {
                self.cancel_pending_mobile_text_touch();
                self.pending_selectable_span_press = None;
            }
            // A drag, long press or scroll that wins the arena after the
            // press reached a button cancels the button (Flutter's
            // `InkWell` loses the arena and gets `onTapCancel`).
            if phase != PointerPhase::Down
                && active_primary
                && let Some(pressed) = self.pressed_button.take()
            {
                let _ = self
                    .tree
                    .set_button_interaction(pressed, None, Some(false), None);
                self.tree.button_ink(pressed, ButtonInk::Cancel);
            }
            self.release_legacy_pointer(device, pointer, phase, primary_changed);
            return Some(EventTarget {
                element,
                action: None,
            });
        }
        // A raw detector has already been routed. If no ordinary member
        // handles the event, preserve the raw target for runtime fallback.
        if let Some(element) = raw_target {
            if active_primary && phase != PointerPhase::Down {
                self.cancel_pending_mobile_text_touch();
                self.pending_selectable_span_press = None;
            }
            self.frame_requested = true;
            self.release_legacy_pointer(device, pointer, phase, primary_changed);
            return Some(EventTarget {
                element,
                action: None,
            });
        }
        // Editable selection handles can claim a second contact without
        // giving it ownership of the legacy editor or scrollbar stream.
        if !legacy_pointer {
            if phase == PointerPhase::Down
                && primary_changed
                && !self.tree.hits_text_toolbar(&hit)
                && let Some(field) = self.text_handle_press(stream, position, kind, None)
            {
                self.frame_requested = true;
                return Some(EventTarget {
                    element: field,
                    action: None,
                });
            }
            return None;
        }
        if self
            .tree
            .automatic_scrollbar_pointer_with_hit(phase, position, kind, &hit)
        {
            self.cancel_pending_mobile_text_touch();
            self.frame_requested = true;
            self.release_legacy_pointer(device, pointer, phase, primary_changed);
            return None;
        }
        let text_target = self.tree.text_field_for_hit(&hit);
        let selectable_target = self.tree.selectable_text_for_hit(&hit).or_else(|| {
            (phase == PointerPhase::Down && kind == PointerDeviceKind::Mouse)
                .then(|| self.tree.selectable_region_pointer_start(&hit, position))
                .flatten()
        });
        let target = self.button_target(&hit);
        let result = match phase {
            PointerPhase::Enter | PointerPhase::Exit => {
                unreachable!("pointer boundary handled above")
            }
            PointerPhase::Move => {
                if self.move_editable_scroll_drag(position) {
                    return None;
                }
                if let Some(press) = self.pending_mobile_text_touch
                    && !press.within_slop(position)
                {
                    if press.was_focused && self.focused == Some(press.field) {
                        // The editor can still follow an Android finger
                        // drag, but this contact is no longer a tap.
                        self.pending_mobile_text_touch = None;
                        self.text_long_press = None;
                        self.text_taps = None;
                    } else {
                        self.cancel_pending_mobile_text_touch();
                    }
                }
                self.text_long_press_moved(position);
                // A started long press extends by word and owns the move.
                let long_press_owns_move = self.text_long_press_move(position, selectable_target);
                if let Some(field) = self
                    .captured_text_field
                    .filter(|_| !long_press_owns_move && self.pending_mobile_text_touch.is_none())
                    && !self.text_handle_withholds_drag(stream, position)
                {
                    self.text_field_primary_drag(field, position, kind);
                    self.frame_requested = true;
                }
                if self.pending_selectable_span_press.is_some()
                    && self
                        .tree
                        .selectable_drag_defers_press(gesture_window, device, pointer)
                    && self
                        .tree
                        .selectable_drag_can_update(gesture_window, device, pointer)
                {
                    self.begin_deferred_selectable_span_drag();
                }
                if let Some(label) = self
                    .captured_selectable_text
                    .filter(|_| !long_press_owns_move)
                    && self
                        .tree
                        .selectable_drag_can_update(gesture_window, device, pointer)
                {
                    if let Some(target) =
                        self.selectable_text_primary_drag(label, selectable_target, position, kind)
                    {
                        self.captured_selectable_text = Some(target);
                        self.set_focus(Some(target));
                        self.frame_requested = true;
                    }
                    if kind == PointerDeviceKind::Mouse {
                        self.update_selection_edge_scroll(position, now);
                    }
                }
                if hover_capable {
                    self.set_hover(target.map(|(element, _)| element));
                }
                target.map(|(element, action)| EventTarget { element, action })
            }
            PointerPhase::Down => {
                self.pending_selectable_span_press = None;
                if selectable_target.is_none()
                    || self.selectable_taps.is_some_and(|run| run.kind != kind)
                {
                    self.selectable_taps = None;
                }
                // Long press follows the pointer kind: touch and stylus only on
                // selectable text (`_kLongPressSelectionDevices`), any device
                // on text fields.
                let touch = matches!(
                    kind,
                    PointerDeviceKind::Touch
                        | PointerDeviceKind::Stylus
                        | PointerDeviceKind::InvertedStylus
                );
                // A touch on a visible selection handle drags it instead of
                // pressing the field: no focus change, no long press. In the
                // handle's padding both compete.
                if let Some(field) = self.text_handle_press(stream, position, kind, text_target) {
                    self.frame_requested = true;
                    return Some(EventTarget {
                        element: field,
                        action: None,
                    });
                }
                if let Some(label) = selectable_target {
                    if self
                        .tree
                        .selectable_drag_defers_press(gesture_window, device, pointer)
                    {
                        self.captured_selectable_text = None;
                        self.pending_selectable_span_press =
                            Some(text_gestures::SelectableSpanPress {
                                label,
                                position,
                                device,
                                menu_was_showing: selectable_tap_menu_was_showing,
                            });
                        return Some(EventTarget {
                            element: label,
                            action: None,
                        });
                    }
                    self.set_focus(Some(label));
                    self.captured_selectable_text = Some(label);
                    self.selectable_tap_menu_was_showing = selectable_tap_menu_was_showing;
                    if self.selectable_text_primary_down(label, position, kind, device) {
                        if touch && self.selectable_tap_allows_long_press(kind) {
                            self.text_long_press_begin(
                                text_gestures::LongPressTarget::Label(label),
                                position,
                                true,
                                false,
                            );
                        }
                        self.frame_requested = true;
                        return Some(EventTarget {
                            element: label,
                            action: None,
                        });
                    }
                }
                if kind == PointerDeviceKind::Touch
                    && selectable_target.is_none()
                    && text_target.is_none()
                    && target.is_none()
                    && let Some((label, probe)) =
                        self.tree.selectable_padding_long_press(&hit, position)
                {
                    self.captured_selectable_text = Some(label);
                    self.text_long_press_begin(
                        text_gestures::LongPressTarget::Label(label),
                        position,
                        true,
                        false,
                    );
                    if let Some(press) = self.text_long_press.as_mut() {
                        press.word_probe = Some(probe);
                    }
                    self.frame_requested = true;
                    return Some(EventTarget {
                        element: label,
                        action: None,
                    });
                }
                if selectable_target.is_none()
                    && text_target.is_none()
                    && target.is_none()
                    && let Some((element, interaction)) =
                        self.tree.window_interaction_with_hit(&hit)
                    && let (Some(window_id), Some(manager)) =
                        (self.window_id, self.window_manager.as_ref())
                {
                    let operation = match interaction {
                        WindowInteraction::Move => WindowOperation::BeginMoveDrag,
                        WindowInteraction::Resize(direction) => {
                            WindowOperation::BeginResizeDrag(direction)
                        }
                    };
                    if manager.send_window_operation(window_id, operation) {
                        self.release_legacy_pointer(device, pointer, phase, primary_changed);
                        return Some(EventTarget {
                            element,
                            action: None,
                        });
                    }
                }
                let text_target_was_focused =
                    text_target.is_some_and(|field| self.focused == Some(field));
                // Mobile editing gestures still apply inside the field
                // on the web. Only the native mobile outside-touch policy
                // keeps focus and the text-input connection open.
                let mobile_touch = kind == PointerDeviceKind::Touch
                    && matches!(
                        self.text_shortcut_platform,
                        TextShortcutPlatform::Android | TextShortcutPlatform::Ios
                    );
                let ignores_text_pointer = text_target
                    .is_some_and(|field| self.text_field_leaves_pointer_to_caller(field));
                // Android places the caret on a completed finger tap.
                // A press that becomes a scroll or is canceled must not
                // move the existing selection at pointer-down time.
                let builder_disables_selection = text_target
                    .is_some_and(|field| self.tree.text_field_builder_disables_selection(field));
                let deferred_text_touch = !ignores_text_pointer
                    && (builder_disables_selection
                        || mobile_touch
                            && text_target.is_some_and(|field| {
                                !text_target_was_focused
                                    || (self.text_shortcut_platform
                                        == TextShortcutPlatform::Android
                                        && !self.continues_text_tap_series(
                                            field,
                                            position,
                                            self.input_now(),
                                        ))
                            }));
                let keep_text_field_focus = text_target.is_none()
                    && self.focused.is_some_and(|focused| {
                        self.tree.is_text_field(focused)
                            && (notified_text_outside
                                || (mobile_touch && !self.browser_text_input)
                                || self.tree.preserves_editable_group_with_hit(focused, &hit))
                    });
                // Flutter on desktop: a press focuses the text field it hits, a
                // press outside a focused text field unfocuses it
                // (`EditableText` tap-outside), and any other press leaves
                // focus where it is. Buttons and gesture detectors do not
                // request focus on tap, so a focused node (a media player's
                // key handler) keeps its keys after a click elsewhere.
                let focused_text_field = self
                    .focused
                    .is_some_and(|focused| self.tree.is_text_field(focused));
                if !deferred_text_touch && !ignores_text_pointer {
                    self.set_focus_with_external_selection(
                        if keep_text_field_focus {
                            self.focused
                        } else if text_target.is_some() || focused_text_field {
                            text_target
                        } else {
                            self.focused
                        },
                        false,
                    );
                }
                // Flutter's EditableText only installs its selection gestures
                // while `_userSelectionEnabled` (`!readOnly || !obscureText`)
                // holds; a read-only obscured field keeps focus but no caret.
                self.captured_text_field = text_target.filter(|field| {
                    !ignores_text_pointer
                        && !builder_disables_selection
                        && self.text_field_pointer_selection_enabled(*field)
                });
                if let Some(field) = text_target
                    && !ignores_text_pointer
                {
                    let shift = self.keyboard_modifiers.shift();
                    if mobile_touch {
                        self.begin_editable_scroll_drag(
                            field,
                            position,
                            focused_toolbar_before_down == Some(field),
                        );
                    }
                    if deferred_text_touch {
                        self.pending_mobile_text_touch =
                            Some(text_gestures::PendingMobileTextTouch {
                                field,
                                position,
                                menu_was_showing: text_menu_was_showing,
                                was_focused: text_target_was_focused,
                                shift,
                            });
                    }
                    if self.captured_text_field.is_some() {
                        if !deferred_text_touch {
                            self.text_field_primary_down(
                                field,
                                position,
                                text_target_was_focused,
                                kind,
                                text_menu_was_showing,
                                shift,
                            );
                        }
                        self.text_long_press_begin(
                            text_gestures::LongPressTarget::Field(field),
                            position,
                            touch,
                            !text_target_was_focused,
                        );
                    } else if builder_disables_selection && kind == PointerDeviceKind::Touch {
                        self.text_long_press_begin(
                            text_gestures::LongPressTarget::FieldToolbar(field),
                            position,
                            true,
                            !text_target_was_focused,
                        );
                    }
                    self.frame_requested = true;
                    return Some(EventTarget {
                        element: field,
                        action: None,
                    });
                }
                if hover_capable {
                    self.set_hover(target.map(|(element, _)| element));
                }
                self.pressed_button = target.map(|(element, _)| element);
                if let Some(element) = self.pressed_button {
                    let _ = self
                        .tree
                        .set_button_interaction(element, None, Some(true), None);
                    self.tree.button_ink(element, ButtonInk::Down(position));
                    self.frame_requested = true;
                }
                target.map(|(element, action)| EventTarget { element, action })
            }
            PointerPhase::Up => {
                self.pending_selectable_span_press = None;
                if self.finish_editable_scroll_drag(true) {
                    self.release_legacy_pointer(device, pointer, phase, primary_changed);
                    return None;
                }
                if let Some(press) = self.pending_mobile_text_touch {
                    if press.within_slop(position)
                        && text_target == Some(press.field)
                        && self.tree.can_request_focus(press.field)
                        && (!press.was_focused || self.focused == Some(press.field))
                    {
                        self.pending_mobile_text_touch = None;
                        let was_focused = self.focused == Some(press.field);
                        self.set_focus_with_external_selection(Some(press.field), false);
                        if self.tree.text_field_builder_disables_selection(press.field) {
                            // A single tap still delegates to requestKeyboard.
                            self.text_input_show_requested = true;
                        } else if self.captured_text_field == Some(press.field) {
                            self.text_field_primary_down(
                                press.field,
                                press.position,
                                was_focused,
                                kind,
                                press.menu_was_showing,
                                press.shift,
                            );
                        }
                    } else {
                        self.cancel_pending_mobile_text_touch();
                    }
                }
                let was_long_press = self
                    .text_long_press
                    .as_ref()
                    .is_some_and(|press| press.started);
                let pending_label_tap = self.text_long_press.is_some_and(|press| {
                    !press.started
                        && press.word_probe.is_none()
                        && matches!(press.target, text_gestures::LongPressTarget::Label(_))
                });
                self.text_long_press_end(position);
                if self.captured_text_field.take().is_some() {
                    self.text_field_primary_up(position, kind, was_long_press);
                }
                if let Some(label) = self.captured_selectable_text.take() {
                    let was_showing = std::mem::take(&mut self.selectable_tap_menu_was_showing);
                    self.selectable_text_primary_up(
                        label,
                        position,
                        kind,
                        pending_label_tap,
                        was_showing,
                    );
                }
                self.finalize_selectable_gesture();
                let pressed = self.pressed_button.take();
                let valid = pressed
                    .zip(target)
                    .filter(|(pressed, (target, _))| pressed == target)
                    .map(|(_, target)| target);
                if let Some(element) = pressed {
                    let _ = self
                        .tree
                        .set_button_interaction(element, None, Some(false), None);
                    let ink = if valid.is_some() {
                        ButtonInk::Confirm
                    } else {
                        ButtonInk::Cancel
                    };
                    self.tree.button_ink(element, ink);
                }
                if let Some((element, action)) = valid {
                    if let Some(action) = action {
                        self.activate_action(action);
                    }
                    Some(EventTarget { element, action })
                } else {
                    None
                }
            }
            PointerPhase::Cancel => {
                self.pending_selectable_span_press = None;
                self.captured_text_field = None;
                self.cancel_text_long_press();
                self.finish_editable_scroll_drag(false);
                self.captured_selectable_text = None;
                self.finalize_selectable_gesture();
                self.selectable_taps = None;
                if let Some(element) = self.pressed_button.take() {
                    let _ = self
                        .tree
                        .set_button_interaction(element, None, Some(false), None);
                    self.tree.button_ink(element, ButtonInk::Cancel);
                    self.frame_requested = true;
                }
                None
            }
        };
        self.release_legacy_pointer(device, pointer, phase, primary_changed);
        result
    }
    fn button_target(&self, hit: &PointerHitTest) -> Option<(ElementId, Option<ActionId>)> {
        hit.target()
            .and_then(|render| self.tree.element_for_render(render))
            .and_then(|element| self.tree.button_ancestor(element))
    }
    /// Hit tests still pointers against final frame geometry once. Native
    /// button styling can use the result for this paint, but MouseTracker
    /// delivers region and span transitions after painting.
    fn collect_stationary_hover_hits(
        &mut self,
    ) -> impl Iterator<Item = (RawPointerEvent, PointerHitTest)> + use<> {
        let mut first = None;
        let mut others = Vec::new();
        if let Some(primary) = self.hover_devices.latest() {
            self.tree.refresh_follower_links_for_geometry();
            let primary_key = primary.hover_device_identity();
            let mut target = None;
            let mut index = 0;
            while let Some(sample) = self.hover_devices.sample_at(index) {
                index += 1;
                let hit = self.tree.pointer_hit_test(sample.position);
                if self.legacy_pointer.is_none() && sample.hover_device_identity() == primary_key {
                    target = self.button_target(&hit).map(|(id, _)| id);
                }
                if first.is_none() {
                    first = Some((sample, hit));
                } else {
                    others.push((sample, hit));
                }
            }
            if self.legacy_pointer.is_none() {
                self.set_hover(target);
            }
        }
        // Keep the common single-device case inline.
        first.into_iter().chain(others)
    }

    fn deliver_stationary_hover_hits(
        &mut self,
        hits: impl Iterator<Item = (RawPointerEvent, PointerHitTest)>,
    ) {
        let window = self.gesture_window();
        let mut now = None;
        for (sample, hit) in hits {
            let event = RawPointerEvent {
                local_position: sample.position,
                delta: Offset::ZERO,
                local_delta: Offset::ZERO,
                time: *now.get_or_insert_with(|| self.input_now()),
                ..sample
            };
            self.tree.refresh_mouse_hover_in_window(window, event, &hit);
            self.update_mouse_cursor(sample, &hit);
        }
    }

    fn refresh_primary_button_hover(&mut self) {
        if self.legacy_pointer.is_none() {
            let target = self.hover_devices.latest().and_then(|event| {
                let hit = self.tree.pointer_hit_test(event.position);
                self.button_target(&hit).map(|(id, _)| id)
            });
            self.set_hover(target);
        }
    }

    /// Whether at least one hover-capable device has a known window position.
    #[must_use]
    pub fn has_hover_device(&self) -> bool {
        !self.hover_devices.is_empty()
    }

    /// Observes transitions between no positioned hover device and at least
    /// one. Signals are delivered after region callbacks, not for movement or
    /// for adding/removing a device while another remains connected.
    pub fn add_hover_device_connection_listener(
        &mut self,
        listener: impl Fn(bool) + 'static,
    ) -> incular_core::ChangeNotifierSubscription {
        self.hover_devices.add_connection_listener(listener)
    }

    fn release_legacy_pointer(
        &mut self,
        device: u64,
        pointer: u64,
        phase: PointerPhase,
        primary_changed: bool,
    ) {
        if (phase == PointerPhase::Cancel || (phase == PointerPhase::Up && primary_changed))
            && self.legacy_pointer == Some((device, pointer))
        {
            self.cancel_pending_mobile_text_touch();
            self.legacy_pointer = None;
        }
    }

    fn update_mouse_cursor(&mut self, event: RawPointerEvent, hit: &PointerHitTest) {
        let scrollbar = if event.kind == incular_core::PointerDeviceKind::Mouse {
            self.tree.explicit_scrollbar_mouse_cursor(
                event.position,
                hit,
                self.legacy_pointer == Some((event.device, event.pointer)),
            )
        } else {
            None
        };
        let cursor = match scrollbar.unwrap_or_else(|| self.tree.mouse_cursor_for_hit(hit)) {
            MouseCursor::Defer => MouseCursor::Basic,
            cursor => cursor,
        };
        if self.hover_devices.set_cursor(event, cursor)
            && let Some(handler) = &self.mouse_cursor_update_handler
        {
            handler(MouseCursorUpdate {
                device: event.device,
                pointer: event.pointer,
                kind: event.kind,
                cursor,
            });
        }
    }

    /// Installs a host callback for future per-device cursor activations.
    /// A matching cursor is not sent twice. Removing a device ends its
    /// session without issuing another activation.
    pub fn set_mouse_cursor_update_handler(
        &mut self,
        handler: Option<Rc<dyn Fn(MouseCursorUpdate)>>,
    ) {
        self.mouse_cursor_update_handler = handler;
    }

    /// Returns the cursor of one device's active hover session. If no device
    /// identifier is available (zero), the pointer identifier is the key.
    #[must_use]
    pub fn mouse_cursor_for_device(&self, device: u64, pointer: u64) -> Option<MouseCursor> {
        self.hover_devices.cursor_for(device, pointer)
    }

    /// The single cursor exposed to desktop hosts, selected by the most
    /// recently positioned device. With no hover device it is basic.
    #[must_use]
    pub fn effective_mouse_cursor(&self) -> MouseCursor {
        self.hover_devices
            .latest_cursor()
            .unwrap_or(MouseCursor::Basic)
    }
    pub(crate) fn set_focus(&mut self, next: Option<ElementId>) {
        self.set_focus_with_external_selection(next, true);
    }

    fn set_focus_with_external_selection(&mut self, next: Option<ElementId>, external: bool) {
        self.set_focus_inner(next, external, false);
    }

    fn set_focus_inner(
        &mut self,
        next: Option<ElementId>,
        external: bool,
        from_directional_traversal: bool,
    ) {
        // Admit the new target before touching the old one. A hit on a
        // disabled or excluded editor is not permission to retire the
        // current native client or cancel its composing text.
        if next.is_some_and(|target| !self.tree.can_request_focus(target)) {
            return;
        }
        if !from_directional_traversal {
            self.directional_focus_history = None;
        }
        // Explicit input (including clearing focus) wins over a pending initial
        // autofocus request, even when it leaves the focused element unchanged.
        self.initial_focus = InitialFocus::Settled;
        let next_node = next.and_then(|element| self.tree.focus_node_at(element));
        let next_view = next.and_then(|element| self.tree.view_containing_focus(element));
        let new_view = next_view
            .as_ref()
            .filter(|owner| {
                self.focused_view_owner
                    .as_ref()
                    .is_none_or(|previous| !previous.same_view(owner))
            })
            .cloned();
        self.focused_view_owner = next_view;
        if self.focused == next && self.primary_focus_node == next_node {
            if let Some(view) = new_view {
                view.request_focus();
            }
            return;
        }
        if let Some((modal, opener)) = next.zip(self.focused)
            && self.tree.modal_scope_at(modal).is_some()
            && self
                .modal_focus_returns
                .iter()
                .all(|&(known, _)| known != modal)
        {
            self.modal_focus_returns.push((modal, opener));
        }
        let in_next_focus_chain = |owner| {
            next.is_some_and(|leaf| {
                self.tree
                    .mounted_focus_ancestors(leaf)
                    .any(|ancestor| ancestor == owner)
            })
        };
        let detach_browser_selection = self
            .browser_selection_region
            .is_some_and(|owner| !in_next_focus_chain(owner));
        // Flutter clears a blurred selection only while the app is running.
        // Native menu ownership, on the other hand, always ends at blur.
        let blurred_regions: Vec<_> = if self.lifecycle == ApplicationLifecycle::Active {
            self.focused
                .into_iter()
                .flat_map(|leaf| self.tree.mounted_focus_ancestors(leaf))
                .filter(|&owner| {
                    self.tree.selectable_keyboard_region(owner) == Some(owner)
                        && !in_next_focus_chain(owner)
                })
                .collect()
        } else {
            Vec::new()
        };
        if let Some(region) = self.active_selectable_handles
            && next.and_then(|target| self.tree.selectable_keyboard_region(target)) != Some(region)
        {
            self.hide_selectable_region_handles(region);
        }
        // An optional presentation wrapper can remount the render field
        // without changing the app's focus node or editing model. That is
        // not a new keyboard client: old-client IME commits still belong
        // to this editor. Require retirement of the old element so an
        // ordinary focus move never reuses another mounted field's client.
        let reattached_editor = self.focused.zip(next).filter(|(previous, current)| {
            previous != current
                && !self.tree.element_exists(*previous)
                && next_node.is_some()
                && self.primary_focus_node == next_node
                && self.tree.text_field_is_editable(*current)
                && self
                    .tree
                    .text_controller(*current)
                    .is_some_and(|controller| {
                        self.focused_selection_lease
                            .as_ref()
                            .is_some_and(|lease| lease.belongs_to(&controller))
                    })
        });
        if let Some((previous, current)) = reattached_editor {
            for connection in [
                &mut self.text_input_client,
                &mut self.last_text_input_client,
            ]
            .into_iter()
            .flatten()
            {
                if connection.target == previous {
                    connection.target = current;
                }
            }
            if let Some(owner) = self.ime_composition.as_mut()
                && owner.field == previous
            {
                owner.field = current;
            }
            if let Some(history) = self.text_histories.remove(&previous) {
                self.text_histories.insert(current, history);
            }
        } else {
            // A real focus change ends the old field's composition.
            self.cancel_ime_composition();
        }
        if let Some(next) = next
            && self.tree.dismiss_transients_for_focus(next) > 0
        {
            self.frame_requested = true;
        }
        if let Some(previous) = self.focused {
            if let Some(controller) = self.tree.text_controller(previous) {
                // A whole editing-state update can own a composing range
                // even without a live preedit overlay. Retire it on blur
                // before a new attachment snapshots the shared controller.
                controller.clear_composing();
            }
            self.tree.set_keyboard_focus(previous, false);
            let _ = self.tree.set_focused(previous, false, self.input_now());
            self.hide_text_field_overlays(previous);
            self.cancel_text_handle_drag();
        }
        self.cancel_editor_paste_after_focus_change(next);
        self.focused = next;
        if next.is_none() {
            self.selectable_taps = None;
        }
        self.focused_selection_overlay_ready.set(false);
        self.primary_focus_node = next_node;
        let focus_policy = self.sync_focused_selection_lease();
        if detach_browser_selection {
            self.clear_browser_selection_projection();
        }
        self.tree.sync_hosted_focus_chain(next);
        for region in blurred_regions {
            self.clear_selectable_region_selection(region);
        }
        if let Some(current) = next {
            let adjusted_selection = self
                .tree
                .text_controller(current)
                .is_some_and(|controller| controller.selection_if_set().is_none())
                || (external
                    && focus_policy
                        .as_ref()
                        .is_some_and(|(_, select_all)| *select_all));
            self.focused_selection_overlay_ready.set(adjusted_selection);
            if external && let Some((controller, true)) = focus_policy {
                controller.select_all();
            }
            let _ = self.tree.set_focused(current, true, self.input_now());
            self.tree.set_keyboard_focus(current, true);
            if self.tree.is_text_field(current) {
                let _ = self.ensure_text_history(current);
            }
        }
        self.frame_requested = true;
        self.sync_text_input_client();
        if let Some(view) = new_view {
            view.request_focus();
        }
        for failure in self.primary_focus_changes.notify_collecting_panics() {
            let message = failure
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| failure.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("non-string primary focus listener panic");
            use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};
            FlutterError::report_error(
                &FlutterErrorDetails::new(message)
                    .library("foundation library")
                    .context(ErrorDescription::new(
                        "while dispatching notifications for FocusManager",
                    )),
            );
        }
    }

    fn sync_focused_selection_lease(&mut self) -> Option<(TextEditingController, bool)> {
        let policy = self.focused.and_then(|current| {
            let desktop = cfg!(target_arch = "wasm32")
                || matches!(
                    self.text_shortcut_platform,
                    TextShortcutPlatform::Linux
                        | TextShortcutPlatform::MacOs
                        | TextShortcutPlatform::Windows,
                );
            self.tree.editable_focus_selection_policy(current, desktop)
        });
        match (&self.focused_selection_lease, &policy) {
            (None, None) => {}
            (Some(current), Some((controller, select_all)))
                if current.matches(controller, *select_all) => {}
            _ => {
                self.focused_selection_lease = None;
                self.focused_selection_lease = policy
                    .as_ref()
                    .map(|(controller, select_all)| controller.bind_focused_selection(*select_all));
            }
        }
        policy
    }

    /// Applies a focus change made directly on a [`FocusNode`]: the requested
    /// node becomes the runtime's focus (releasing the previous one), and an
    /// unfocused current node clears it.
    pub(crate) fn adopt_external_focus_change(&mut self) {
        if let Some((next, from_editor, returns_from_auxiliary)) = self.take_external_focus_change()
        {
            let same_node = self.primary_focus_node.as_ref().is_some_and(|previous| {
                next.and_then(|id| self.tree.focus_node_at(id)).as_ref() == Some(previous)
            });
            self.set_focus_with_external_selection(next, !same_node && !from_editor);
            if returns_from_auxiliary {
                self.return_focus_from_auxiliary(next);
            }
        }
    }

    fn has_focused_auxiliary(&self) -> bool {
        let Some((manager, owner)) = self.window_manager.as_ref().zip(self.window_id) else {
            return false;
        };
        let Some(registry) = manager.registry.upgrade() else {
            return false;
        };
        registry.try_borrow().is_ok_and(|registry| {
            registry.slots.iter().any(|slot| {
                slot.record
                    .as_ref()
                    .is_some_and(|record| record.parent == Some(owner) && record.native_focused)
            })
        })
    }

    fn return_focus_from_auxiliary(&mut self, target: Option<ElementId>) {
        let Some(target) = target else {
            return;
        };
        if self.pending_return_from_auxiliary
            || self.focused != Some(target)
            || self.tree.view_containing_focus(target).is_some()
        {
            return;
        }
        let Some((manager, window)) = self.window_manager.as_ref().zip(self.window_id) else {
            return;
        };
        self.pending_return_from_auxiliary = manager
            .bridge
            .send(incular_platform::WindowCommand::new(
                window,
                WindowOperation::RequestFocus,
            ))
            .is_ok();
    }

    fn take_external_focus_change(&mut self) -> Option<(Option<ElementId>, bool, bool)> {
        self.tree.refresh_hosted_scope_membership();
        if let Some((_, host_order)) = self.pending_view_entry
            && self.tree.has_newer_hosted_focus_request(host_order)
        {
            self.pending_view_entry = None;
        }
        // Scanning focusable elements allocates, so only look when some
        // focus node changed since the last check.
        let epoch = self.tree.focus_epoch();
        let replaced = self.primary_focus_node_replaced();
        if !replaced && self.adopted_focus_epoch == Some(epoch) {
            return None;
        }
        let current = if replaced { None } else { self.focused };
        // Focus observers can queue another request while a transition is
        // being delivered. Do not acknowledge that newer request here.
        self.adopted_focus_epoch = Some(epoch);
        let returns_from_auxiliary = self.has_focused_auxiliary();
        if !returns_from_auxiliary {
            self.pending_return_from_auxiliary = false;
        }
        if let Some((target, from_editor)) = self
            .tree
            .take_native_focus_change(current, returns_from_auxiliary)
        {
            return Some((target, from_editor, returns_from_auxiliary && !from_editor));
        }
        // Explicit requests have already won. If a widget moved under a
        // new parent with the same FocusNode, keep its primary focus. This
        // repair is local and must not ask the native window to activate.
        replaced
            .then(|| {
                self.primary_focus_node
                    .as_ref()
                    .and_then(|node| {
                        let old_element_is_gone =
                            self.focused.is_some_and(|id| !self.tree.element_exists(id));
                        if old_element_is_gone {
                            self.tree.reattached_primary_focus_target(node)
                        } else {
                            self.tree.reattached_autofocus_target(node)
                        }
                    })
                    .or_else(|| self.tree.focus_fallback_after_node_detached())
            })
            .map(|next| (next, false, false))
    }

    fn settle_scope_autofocus(&mut self, before_build: bool) {
        let pending = self.tree.take_scope_autofocus(before_build);
        if pending.is_empty() {
            return;
        }
        let direct = self.take_external_focus_change();
        if let Some(next) = self.tree.finish_hosted_scope_autofocus(pending) {
            self.set_focus_with_external_selection(Some(next), false);
        } else if let Some((next, _, returns_from_auxiliary)) = direct {
            self.set_focus(next);
            if returns_from_auxiliary {
                self.return_focus_from_auxiliary(next);
            }
        }
    }

    fn primary_focus_node_replaced(&self) -> bool {
        self.focused.is_some_and(|element| {
            self.primary_focus_node
                .as_ref()
                .is_some_and(|node| self.tree.focus_node_at(element).as_ref() != Some(node))
        })
    }

    fn reconcile_focus_and_selection_captures(&mut self, editor_reattachment_pending: bool) {
        if self.parked_focus.as_ref().is_some_and(|parked| {
            !self.tree.element_exists(parked.target)
                || self.tree.focus_node_at(parked.target) != parked.node
        }) {
            self.parked_focus = None;
        }
        if self.pending_mobile_text_touch.is_some_and(|press| {
            !self.tree.is_text_field(press.field)
                || !self.tree.can_request_focus(press.field)
                || self.text_field_leaves_pointer_to_caller(press.field)
                || (press.was_focused && self.focused != Some(press.field))
        }) {
            self.cancel_pending_mobile_text_touch();
        }
        if self.captured_text_field.is_some_and(|field| {
            !self.tree.is_text_field(field)
                || !self.tree.can_request_focus(field)
                || self.text_field_leaves_pointer_to_caller(field)
        }) {
            self.captured_text_field = None;
        }
        self.reconcile_editor_pointer_routes();
        if self.captured_selectable_text.is_some_and(|label| {
            !self.tree.is_selectable_text(label) || !self.tree.can_request_focus(label)
        }) {
            self.captured_selectable_text = None;
            self.finalize_selectable_gesture();
            self.selectable_taps = None;
        }
        // A GlobalKey can move into a layout builder even after it was
        // detached during rebuild. Keep the old focus path until layout
        // either reattaches the target or truly unmounts it; clearing it
        // early drops the scope history needed for fallback.
        if editor_reattachment_pending
            || self
                .focused
                .is_some_and(|id| self.tree.awaiting_global_reattachment(id))
        {
            return;
        }
        let focus_unmounted = self
            .focused
            .is_some_and(|focused| !self.tree.element_exists(focused));
        if self.primary_focus_node_replaced() {
            self.adopt_external_focus_change();
        }
        if let Some(focused) = self.focused
            && !self.tree.can_request_focus(focused)
        {
            let fallback = self.tree.focus_fallback_after_exclusion(focused);
            self.set_focus(fallback);
        }
        self.return_focus_from_closed_modals(focus_unmounted);
        self.tree.sync_hosted_focus_chain(self.focused);
        self.sync_focused_selection_lease();
        self.reconcile_button_tenure();
    }

    /// Gives the focus that went with a closed dialog or sheet back to what
    /// had it before, unless the app has already put it on another control.
    fn return_focus_from_closed_modals(&mut self, focus_unmounted: bool) {
        let mut opener = None;
        while let Some(&(modal, before)) = self.modal_focus_returns.last()
            && !self.tree.element_exists(modal)
        {
            self.modal_focus_returns.pop();
            opener = Some(before);
        }
        // Without a focused control, the fallback is a scope or nothing.
        let vacant = self.focused.is_none_or(|focused| {
            self.tree
                .focus_node_at(focused)
                .is_some_and(|node| node.scope_owner().is_some())
        });
        if focus_unmounted
            && vacant
            && let Some(opener) = opener
            && self.tree.element_exists(opener)
        {
            self.set_focus_with_external_selection(Some(opener), false);
        }
    }

    fn reconcile_button_tenure(&mut self) {
        // Pressed tenure belongs to a still-pressable button element.
        // `button_ancestor` already filters disabled and missing elements,
        // so reuse it instead of restating button liveness here. A stale
        // press clears its visual when still mounted and never activates.
        if self.pressed_button.is_some_and(|pressed| {
            self.tree
                .button_ancestor(pressed)
                .map(|(ancestor, _)| ancestor)
                != Some(pressed)
        }) && let Some(pressed) = self.pressed_button.take()
        {
            let _ = self
                .tree
                .set_button_interaction(pressed, None, Some(false), None);
            self.frame_requested = true;
        }
        // Hover tenure reuses the single `set_hover` owner so exit callbacks
        // fire for still-mounted buttons; pruned handlers make unmounted exit
        // a silent visual release.
        if self.hovered_button.is_some_and(|hovered| {
            self.tree
                .button_ancestor(hovered)
                .map(|(ancestor, _)| ancestor)
                != Some(hovered)
        }) {
            self.set_hover(None);
        }
    }

    fn sync_mounted_text_histories(&mut self) {
        let epoch = self.tree.text_field_history_epoch();
        if self.text_history_epoch == Some(epoch) {
            return;
        }
        self.text_history_epoch = Some(epoch);
        let clock = self.undo_groups.now().unwrap_or_else(|| self.input_now());
        let fields: Vec<_> = self.tree.text_field_elements().collect();
        for field in fields {
            self.mount_text_history(field, clock);
        }
    }

    fn ensure_text_history(&mut self, field: ElementId) -> Option<UndoHistoryController> {
        let clock = self.undo_groups.now().unwrap_or_else(|| self.input_now());
        self.mount_text_history(field, clock).cloned()
    }

    fn mount_text_history(
        &mut self,
        field: ElementId,
        clock: Instant,
    ) -> Option<&UndoHistoryController> {
        let (tree, histories) = (&self.tree, &mut self.text_histories);
        let editor = tree.text_controller(field)?;
        let replace = histories
            .get(&field)
            .is_none_or(|history| history.editor() != editor);
        if replace {
            histories.insert(
                field,
                UndoHistoryController::new_flutter(
                    editor,
                    &self.undo_groups,
                    clock,
                    self.text_history_keeps_composing_edits,
                ),
            );
        }
        let history = histories.get(&field)?;
        if let Some(max_entries) = tree.text_field_history_max_entries(field)
            && history.max_entries() != max_entries
        {
            history.set_max_entries(max_entries);
        }
        history.bind_widget_controller(tree.text_undo_action_controller(field));
        Some(history)
    }

    /// Flutter's `EditableTextState._scheduleShowCaretOnScreen`: when the
    /// focused field gains focus, its value or selection changes, or the
    /// keyboard covers more of the view, reveal its caret and scroll padding.
    fn show_focused_caret_on_screen(&mut self) -> bool {
        let inset_grew = std::mem::take(&mut self.caret_reveal_after_inset_growth);
        let Some(field) = self.focused.filter(|id| self.tree.is_text_field(*id)) else {
            self.caret_reveal_key = None;
            return false;
        };
        let Some(controller) = self.tree.text_controller(field) else {
            return false;
        };
        let key = (field, controller.revisions().0, controller.selection());
        if !inset_grew && self.caret_reveal_key == Some(key) {
            return false;
        }
        let entering = self
            .caret_reveal_key
            .is_none_or(|(previous, ..)| previous != field);
        self.caret_reveal_key = Some(key);
        // Read-only editors can still take keyboard focus, but focus alone
        // must not pull their selection into either enclosing viewport.
        if entering && !inset_grew && !self.tree.text_field_is_editable(field) {
            return false;
        }
        self.tree.text_field_show_caret_on_screen(field)
    }

    /// Retires the current host connection and clears its editor focus. It
    /// was already closed by the host, so no Hide/Clear is echoed back.
    /// An older connection ID cannot affect a reattached editor.
    pub fn text_input_connection_closed(&mut self, client: TextInputClientId) -> bool {
        let Some(active) = self
            .text_input_client
            .filter(|active| active.client == client)
        else {
            return false;
        };
        self.text_input_client = None;
        self.text_input_commands.retain(|command| match command {
            TextInputCommand::SetClient { configuration, .. } => configuration.client != client,
            TextInputCommand::Update { client: id, .. }
            | TextInputCommand::SetCaretRect { client: id, .. }
            | TextInputCommand::Show { client: id }
            | TextInputCommand::Hide { client: id }
            | TextInputCommand::Clear { client: id } => *id != client,
            TextInputCommand::FinishAutofillContext { .. } => true,
        });
        if self.focused == Some(active.target) {
            if let Some(node) = self.tree.focus_node_at(active.target) {
                // Flutter's connectionClosed unsets focus with the default
                // scope disposition: retire the editor and its scope history,
                // then focus the enclosing scope itself, not another editor.
                node.unfocus();
                self.adopt_external_focus_change();
            }
            if self.focused == Some(active.target) {
                self.set_focus(None);
            }
        }
        true
    }

    /// Tries to refocus the last attached editor on behalf of the host.
    /// The retained element must still be mounted and eligible.
    pub fn text_input_focus_received(&mut self, client: TextInputClientId) -> bool {
        let Some(previous) = self
            .last_text_input_client
            .filter(|previous| previous.client == client)
        else {
            return false;
        };
        self.request_text_input_focus_for(previous.target)
    }

    /// Delivers a focus request to a specific retained editor, including
    /// one newly mounted by a lazy list and not yet attached to the host.
    /// Use the connection-ID entry point for asynchronous channel events.
    pub fn request_text_input_focus_for(&mut self, target: ElementId) -> bool {
        if self.focused == Some(target)
            || !self.tree.is_text_field(target)
            || !self.tree.can_request_focus(target)
        {
            return false;
        }
        self.set_focus(Some(target));
        true
    }

    /// Asks for the keyboard when a tool activates the editor that already has
    /// the focus: the user may have closed the keyboard since.
    fn show_keyboard_again(&mut self, node: SemanticNodeId, element: ElementId) {
        let is_field = self
            .tree
            .semantics()
            .node(node)
            .is_some_and(|node| node.role == incular_semantics::SemanticRole::TextField);
        if is_field
            && let Some(focused) = self.focused
            && self.tree.is_text_field(focused)
            && self.tree.is_descendant_or_self(focused, element)
        {
            self.text_input_show_requested = true;
        }
    }

    /// Applies a user-originated edit to a specific mounted editor. Even an
    /// unchanged value can request focus, but that request is settled at
    /// the next focus boundary. A newer request can win without inheriting
    /// this editor's internal-focus policy.
    pub fn user_update_editable_value(
        &mut self,
        target: ElementId,
        value: incular_text::TextEditingValue,
        cause: incular_text::SelectionChangedCause,
    ) -> bool {
        self.user_update_editable_value_with_metadata(target, value, cause, None)
    }

    pub(crate) fn user_update_editable_value_with_metadata(
        &mut self,
        target: ElementId,
        value: incular_text::TextEditingValue,
        cause: incular_text::SelectionChangedCause,
        metadata: Option<crate::flutter_text_input::FlutterFullEditingMetadata>,
    ) -> bool {
        if !self.tree.can_request_focus(target) {
            return false;
        }
        let Some(controller) = self.tree.text_controller(target) else {
            return false;
        };
        let Some(focus) = self.tree.focus_node_at(target) else {
            return false;
        };
        let (value_changed, content_changed) = controller.with_value(|old| {
            (
                old != &value,
                old.text != value.text || old.composing != value.composing,
            )
        });
        let changed = value_changed
            || metadata.as_ref().is_some_and(|metadata| {
                metadata.unset_selection != controller.selection_if_set().is_none()
                    || metadata.raw_utf16_selection != controller.projected_flutter_selection()
                    || metadata.directional != controller.selection_is_directional()
                    || (value.selection.is_collapsed()
                        && metadata.affinity != controller.caret_affinity())
            });
        if content_changed && !self.tree.text_field_is_editable(target) {
            return false;
        }
        let requests_focus = self.focused != Some(target) && !focus.has_primary_focus();
        if requests_focus {
            focus.request_focus_from_editor();
        }
        if changed {
            let previous = self.observed_editor_selection(target);
            if let Some(metadata) = metadata {
                controller.apply_platform_editing_value_with_utf16_selection(
                    value,
                    !metadata.unset_selection,
                    metadata.affinity,
                    metadata.directional,
                    metadata.raw_utf16_selection,
                );
            } else {
                controller.apply_platform_editing_value(
                    value,
                    true,
                    incular_text::TextAffinity::Downstream,
                    false,
                );
            }
            if content_changed {
                self.hide_text_field_overlays(target);
            }
            self.report_editor_selection_delta(target, previous, cause);
            controller.reset_caret(self.input_now());
            self.flush_text_editing_callback_errors();
        }
        self.frame_requested |= changed || requests_focus;
        true
    }

    fn record_remote_input(&mut self, state: TextInputState) {
        self.text_input_content_stamp = None;
        self.text_input_state = Some(state);
    }

    fn sync_text_input_client(&mut self) {
        self.sync_text_input_client_for_host(false);
    }

    fn sync_text_input_client_for_host(&mut self, resend_client: bool) {
        self.collect_autofill_context_completions();
        // A blink, caret move or unrelated repaint must not scan or copy
        // the whole document. Always sample geometry, ranges and traits.
        let target = self.focused.filter(|&id| self.can_attach_text_input(id));
        let stamp = target.and_then(|id| self.tree.text_field_content_stamp(id));
        let reuse_text = target.is_some_and(|id| {
            self.text_input_state.as_ref().is_some_and(|state| {
                if stamp.is_some() && stamp == self.text_input_content_stamp {
                    return true;
                }
                // Deduplicate host echoes and edits reverted before the frame.
                self.editing_diagnostics.ime_value_comparisons += 1;
                self.tree.text_field_value_matches(
                    id,
                    &state.text,
                    TextSelection::new(state.selection_start, state.selection_end),
                    state
                        .composing
                        .map(|(start, end)| incular_text::TextRange::new(start, end)),
                )
            })
        });
        let snapshot = target.and_then(|id| self.tree.text_field_ime_snapshot(id, !reuse_text));
        let Some((target, snapshot)) = target.zip(snapshot) else {
            if let Some(MountedTextInputConnection { client, .. }) = self.text_input_client.take() {
                self.text_input_commands
                    .push_back(TextInputCommand::Hide { client });
                self.text_input_commands
                    .push_back(TextInputCommand::Clear { client });
            }
            self.text_input_configuration = None;
            self.text_input_state = None;
            self.text_input_content_stamp = None;
            self.text_input_show_requested = false;
            self.text_input_caret_rect = None;
            return;
        };

        let current = self
            .text_input_client
            .filter(|current| current.target == target);
        let client_changed = current.is_none();
        let connection = current.unwrap_or_else(|| {
            let client = TextInputClientId::new(self.next_text_input_client);
            self.next_text_input_client = self
                .next_text_input_client
                .checked_add(1)
                .expect("text input connection IDs exhausted");
            MountedTextInputConnection { client, target }
        });
        let client = connection.client;
        let configuration = TextInputConfiguration {
            client,
            input_type: keyboard_input_type(&snapshot),
            action: resolve_text_input_action(snapshot.input_action, snapshot.input_type),
            multiline: snapshot.multiline,
            enabled: snapshot.enabled,
            read_only: snapshot.read_only,
            obscure_text: snapshot.obscure_text,
            traits: snapshot.traits,
        };
        let composing = snapshot.composing.map(|range| (range.start, range.end));
        let previous = self.text_input_state.take().filter(|_| reuse_text);
        let unchanged = previous.as_ref().is_some_and(|old| {
            old.selection_start == snapshot.selection.base
                && old.selection_end == snapshot.selection.extent
                && old.composing == composing
        });
        let state = TextInputState {
            text: previous.map_or(snapshot.text, |old| old.text),
            selection_start: snapshot.selection.base,
            selection_end: snapshot.selection.extent,
            composing,
        };
        let composing = state.composing.is_some() || self.ime_composition.is_some();
        let configuration_changed = self
            .text_input_configuration
            .as_ref()
            .is_none_or(|previous| {
                if !composing
                    || previous.traits.enable_interactive_selection
                        == configuration.traits.enable_interactive_selection
                {
                    return previous != &configuration;
                }
                // A controls-only trait update need not reattach a keyboard in
                // the middle of composition. Its model-side policy still takes
                // effect immediately, and the next real attachment sends it.
                let mut comparable = configuration.clone();
                comparable.traits.enable_interactive_selection =
                    previous.traits.enable_interactive_selection;
                previous != &comparable
            });
        let view_changed = self.flutter_text_input_view_id != self.sent_flutter_text_input_view_id;
        let pending_same_client = view_changed
            && self.text_input_commands.iter().rev().any(|command| matches!(
                command,
                TextInputCommand::SetClient { configuration, .. } if configuration.client == client
            ));
        let set_client = resend_client
            || client_changed
            || configuration_changed
            || (view_changed && !pending_same_client);
        // The optional bridge reads the current view when draining a
        // pending client command, not when the native command was queued.
        self.sent_flutter_text_input_view_id = self.flutter_text_input_view_id;
        if set_client {
            self.text_input_commands
                .push_back(TextInputCommand::SetClient {
                    configuration: configuration.clone(),
                    state: state.clone(),
                    caret_rect: snapshot.caret_rect,
                });
        } else if !unchanged {
            self.text_input_commands
                .push_back(TextInputCommand::Update {
                    client,
                    state: state.clone(),
                });
        }
        if !set_client && self.text_input_caret_rect != Some(snapshot.caret_rect) {
            self.text_input_commands
                .push_back(TextInputCommand::SetCaretRect {
                    client,
                    rect: snapshot.caret_rect,
                });
        }
        // `SetClient` only attaches the field. A new client is shown because
        // focusing a field opens the keyboard; a configuration change on the
        // same client does not reopen a keyboard the user dismissed.
        let show_requested = std::mem::take(&mut self.text_input_show_requested);
        if show_requested || client_changed {
            self.text_input_commands
                .push_back(TextInputCommand::Show { client });
        }
        self.text_input_client = Some(connection);
        self.last_text_input_client = Some(connection);
        self.text_input_configuration = Some(configuration);
        self.text_input_state = Some(state);
        self.text_input_content_stamp = stamp;
        self.text_input_caret_rect = Some(snapshot.caret_rect);
    }
    /// Moves to the next focus target in the window's Tab order.
    ///
    /// Returns false when no different target can be reached.
    pub fn next_focus(&mut self) -> bool {
        self.focus_next(false)
    }

    /// Moves to the previous focus target in the window's Tab order.
    ///
    /// Returns false when no different target can be reached.
    pub fn previous_focus(&mut self) -> bool {
        self.focus_next(true)
    }

    /// Moves forward from the most recently focused child of the given node's
    /// nearest mounted scope. A fresh scope starts at its first target.
    pub fn next_focus_from(&mut self, node: &incular_widgets::FocusNode) -> bool {
        self.focus_from(node, false)
    }

    /// Moves backward within the given node's mounted scope. A fresh scope
    /// starts at its last target.
    pub fn previous_focus_from(&mut self, node: &incular_widgets::FocusNode) -> bool {
        self.focus_from(node, true)
    }

    fn focus_from(&mut self, node: &incular_widgets::FocusNode, reverse: bool) -> bool {
        self.adopt_external_focus_change();
        self.directional_focus_history = None;
        let (origin, step) =
            self.tree
                .resolve_node_sequential_focus_with_origin(node, self.focused, reverse);
        self.apply_sequential_focus(step, reverse, origin)
    }

    fn focus_next(&mut self, reverse: bool) -> bool {
        self.directional_focus_history = None;
        let step = self.tree.resolve_sequential_focus(self.focused, reverse);
        self.apply_sequential_focus(step, reverse, self.focused)
    }

    fn apply_sequential_focus(
        &mut self,
        step: SequentialFocusResolution,
        reverse: bool,
        origin: Option<ElementId>,
    ) -> bool {
        match step {
            SequentialFocusResolution::Move(next) => {
                let previous = self.focused;
                let delegated = self.set_traversal_focus(next, reverse, false, origin);
                self.focused != previous || (delegated && Some(next) != previous)
            }
            SequentialFocusResolution::LeaveView => {
                self.set_focus(None);
                self.keyboard_traversal_left_view = true;
                false
            }
            SequentialFocusResolution::Unchanged => false,
        }
    }
    /// Returns whether the policy delegated focus and reveal to a callback.
    fn set_traversal_focus(
        &mut self,
        target: ElementId,
        toward_start: bool,
        directional: bool,
        origin: Option<ElementId>,
    ) -> bool {
        use incular_widgets::{EnsureVisible, ScrollPositionAlignmentPolicy, Scrollable};

        let policy = if toward_start {
            ScrollPositionAlignmentPolicy::KeepVisibleAtStart
        } else {
            ScrollPositionAlignmentPolicy::KeepVisibleAtEnd
        };
        if self
            .tree
            .dispatch_custom_focus_request(origin, target, policy)
        {
            return true;
        }
        self.set_focus_inner(Some(target), true, directional);
        if self.focused != Some(target) {
            return false;
        }
        let moved = Scrollable::ensure_visible(
            &self.tree,
            target,
            EnsureVisible::new().alignment_policy(policy),
        );
        self.frame_requested |= moved != 0;
        false
    }

    /// Flutter's native `WidgetsApp` defaults: unmodified arrows traverse
    /// focus, the platform's modifier with an arrow scrolls by a line, and
    /// unmodified PageUp/PageDown scroll by a page.
    fn run_default_focus_key(&mut self, event: &KeyboardEvent) -> bool {
        if event.modifiers.shift() || event.modifiers.alt() {
            return false;
        }
        let ctrl = event.modifiers.ctrl();
        let meta = event.modifiers.meta();
        let unmodified = !ctrl && !meta;
        let line_modifier = if matches!(
            self.text_shortcut_platform,
            TextShortcutPlatform::MacOs | TextShortcutPlatform::Ios
        ) {
            meta && !ctrl
        } else {
            ctrl && !meta
        };
        match event.code {
            Code::PageUp | Code::PageDown if unmodified => {
                self.tree
                    .scroll_nearest_viewport(self.focused, event.code, true)
            }
            Code::ArrowUp | Code::ArrowDown | Code::ArrowLeft | Code::ArrowRight
                if line_modifier =>
            {
                self.tree
                    .scroll_nearest_viewport(self.focused, event.code, false)
            }
            Code::ArrowUp | Code::ArrowDown | Code::ArrowLeft | Code::ArrowRight if unmodified => {
                self.move_directional_focus(event.code)
            }
            _ => false,
        }
    }

    /// Runs a directional focus intent against the mounted focus scope.
    /// Returns whether it actually moved focus.
    pub fn invoke_directional_focus(
        &mut self,
        intent: incular_widgets::DirectionalFocusIntent,
    ) -> bool {
        use incular_widgets::TraversalDirection;
        if intent.ignore_text_fields
            && self
                .focused
                .is_some_and(|focused| self.tree.is_text_field(focused))
        {
            return false;
        }
        let code = match intent.direction {
            TraversalDirection::Up => Code::ArrowUp,
            TraversalDirection::Down => Code::ArrowDown,
            TraversalDirection::Left => Code::ArrowLeft,
            TraversalDirection::Right => Code::ArrowRight,
        };
        self.move_directional_focus(code)
    }

    /// Searches from the current child of the given node's mounted scope.
    /// A scope with no focused child starts at its directional edge.
    pub fn focus_in_direction_from(
        &mut self,
        node: &incular_widgets::FocusNode,
        direction: incular_widgets::TraversalDirection,
    ) -> bool {
        use incular_widgets::TraversalDirection;
        let code = match direction {
            TraversalDirection::Up => Code::ArrowUp,
            TraversalDirection::Down => Code::ArrowDown,
            TraversalDirection::Left => Code::ArrowLeft,
            TraversalDirection::Right => Code::ArrowRight,
        };
        self.adopt_external_focus_change();
        let Some((origin, anchor, scope)) = self.tree.node_directional_origin(node, self.focused)
        else {
            return false;
        };
        if let Some(scope) = scope.as_ref()
            && scope.focused_child().is_none()
            && anchor.is_none_or(|id| self.tree.focus_node_at(id) == Some(scope.scope_focus_node()))
        {
            // An empty scope starts at the leading/trailing geometrical
            // edge, including eligible nested scope anchors. If no stop
            // exists, Flutter requests the origin itself.
            let target = self
                .tree
                .first_directional_descendant(scope, direction)
                .unwrap_or(origin);
            let toward_start =
                matches!(direction, TraversalDirection::Up | TraversalDirection::Left);
            self.directional_focus_history = None;
            let delegated = self.set_traversal_focus(target, toward_start, true, Some(origin));
            return self.focused == Some(target) || delegated;
        }
        self.move_directional_focus_with_origin(code, anchor, Some(origin), Some(scope))
    }

    fn move_directional_focus(&mut self, direction: Code) -> bool {
        self.move_directional_focus_with_origin(direction, self.focused, self.focused, None)
    }

    fn move_directional_focus_with_origin(
        &mut self,
        direction: Code,
        previous: Option<ElementId>,
        origin: Option<ElementId>,
        scope: Option<Option<incular_widgets::FocusScopeNode>>,
    ) -> bool {
        let toward_start = matches!(direction, Code::ArrowUp | Code::ArrowLeft);
        // Opposite input walks the actual visited stops; a new axis or
        // invalidated predecessor starts a fresh geometry search.
        let mut history = self.directional_focus_history.take();
        if let Some(run) = &mut history
            && run.direction != direction
        {
            if reverses_focus_direction(run.direction, direction)
                && let Some(current) = previous
                && let Some((stop, node)) = run.stops.pop()
                && self.tree.focus_node_at(stop) == node
                && self.tree.can_retrace_directional_focus(current, stop)
            {
                self.directional_focus_history = history.filter(|run| !run.stops.is_empty());
                let delegated = self.set_traversal_focus(stop, toward_start, true, origin);
                return self.focused == Some(stop) || delegated;
            }
            history = None;
        }
        let step = match scope {
            Some(scope) => self
                .tree
                .resolve_directional_focus_in_scope(previous, direction, scope),
            None => self.tree.resolve_directional_focus(previous, direction),
        };
        let (next, forward) = match step {
            DirectionalFocusResolution::Move { target, forward } => (target, forward),
            DirectionalFocusResolution::LeaveView => {
                self.set_focus(None);
                return false;
            }
            DirectionalFocusResolution::Unchanged => {
                self.directional_focus_history = history;
                return false;
            }
        };
        if forward
            && let Some(stop) = previous
            && self.tree.can_retrace_directional_focus(next, stop)
        {
            history
                .get_or_insert_with(|| DirectionalFocusHistory {
                    direction,
                    stops: Vec::new(),
                })
                .stops
                .push((stop, self.tree.focus_node_at(stop)));
            self.directional_focus_history = history;
        }
        let delegated = self.set_traversal_focus(next, toward_start, true, origin);
        self.focused == Some(next) || delegated
    }

    /// The portable pressed-key and lock state observed by this runtime.
    #[must_use]
    pub const fn hardware_keyboard(&self) -> &incular_core::HardwareKeyboardState {
        &self.hardware_keyboard
    }

    /// Pressed state of supported, explicitly supplied raw platform packets.
    #[must_use]
    pub const fn legacy_raw_keyboard(&self) -> &crate::LegacyRawKeyboardState {
        &self.legacy_raw_keyboard
    }

    /// Clears only the legacy raw state, without dispatching releases.
    pub fn clear_legacy_raw_keyboard(&mut self) {
        self.legacy_raw_keyboard.clear();
    }

    /// Adds a window-wide hardware key handler. Keep the subscription to
    /// receive events before focused widgets and fallback editing actions.
    pub fn add_hardware_key_handler(
        &self,
        handler: impl Fn(&KeyboardEvent) -> bool + 'static,
    ) -> incular_core::HardwareKeySubscription {
        self.hardware_key_handlers.add(handler)
    }

    /// Adds a hardware handler receiving the origin of the key transition.
    /// Raw-only packets can reconstruct missing modifier events; paired
    /// and portable events retain their supplied origin.
    pub fn add_hardware_key_handler_with_origin(
        &self,
        handler: impl Fn(&KeyboardEvent, HardwareKeyOrigin) -> bool + 'static,
    ) -> incular_core::HardwareKeySubscription {
        self.hardware_key_handlers.add_with_origin(handler)
    }

    /// Reports caught hardware-key callback failures with their original
    /// panic payload and input event. Other callbacks and pressed-state
    /// bookkeeping continue. Without a reporter, failures are logged.
    pub fn set_hardware_key_error_handler(
        &mut self,
        handler: impl Fn(HardwareKeyHandlerError) + 'static,
    ) {
        self.hardware_key_error_handler = Some(Box::new(handler));
    }

    pub fn clear_hardware_key_error_handler(&mut self) {
        self.hardware_key_error_handler = None;
    }

    /// Adds a passive raw keyboard listener in registration order.
    /// Its return cannot consume the event or stop other raw listeners.
    pub fn add_raw_keyboard_listener(
        &mut self,
        listener: impl Fn(&incular_widgets::RawKeyEvent) + 'static,
    ) -> crate::RawKeyboardSubscription {
        self.raw_keyboard_listeners
            .add(self.tree.next_raw_listener_order(), listener)
    }

    /// Receives caught raw listener failures with the original event and
    /// Rust panic payload. Without a reporter the error is logged.
    pub fn set_raw_keyboard_error_handler(
        &mut self,
        handler: impl Fn(crate::RawKeyboardListenerError) + 'static,
    ) {
        self.raw_keyboard_error_handler = Some(Box::new(handler));
    }

    pub fn clear_raw_keyboard_error_handler(&mut self) {
        self.raw_keyboard_error_handler = None;
    }

    fn report_raw_keyboard_error(&self, error: crate::RawKeyboardListenerError) {
        let reported = incular_core::ApplicationErrorHook::dispatch(
            &incular_core::FlutterErrorDetails::new(error.message())
                .library("runtime")
                .context(incular_core::ErrorDescription::new(
                    "while invoking a raw keyboard listener",
                )),
        );
        if let Some(handler) = &self.raw_keyboard_error_handler {
            handler(error);
        } else if !reported {
            framework_fallback_error!(message = %error.message(), "raw keyboard listener failed");
        }
    }

    /// Replaces the default focus and editing route for key messages.
    /// Window-wide hardware callbacks still run independently, first.
    pub fn set_key_message_handler(&mut self, handler: impl Fn(&KeyMessage) -> bool + 'static) {
        self.key_message_route = KeyMessageRoute::Custom(Box::new(handler));
    }

    /// Disables message routing without disabling hardware-state tracking.
    pub fn clear_key_message_handler(&mut self) {
        self.key_message_route = KeyMessageRoute::Disabled;
    }

    /// Reinstates the original window focus and editing route.
    pub fn restore_default_key_message_handler(&mut self) {
        self.key_message_route = KeyMessageRoute::Focus;
    }

    /// Reports a callback panic with its original payload and key message.
    /// Without a reporter the error is logged.
    pub fn set_key_message_error_handler(
        &mut self,
        handler: impl Fn(KeyMessageHandlerError) + 'static,
    ) {
        self.key_message_error_handler = Some(Box::new(handler));
    }

    pub fn clear_key_message_error_handler(&mut self) {
        self.key_message_error_handler = None;
    }

    /// Adds a window-local focus-key handler before the focused node and
    /// its ancestors. A handled result prevents the focus route from running.
    pub fn add_early_focus_key_handler(
        &self,
        handler: impl Fn(&KeyboardEvent) -> KeyEventResult + 'static,
    ) -> FocusKeySubscription {
        self.early_focus_key_handlers.add(handler)
    }

    /// Adds a window-local focus-key handler after the focused route,
    /// when the route did not handle the key. Keep the returned subscription.
    pub fn add_late_focus_key_handler(
        &self,
        handler: impl Fn(&KeyboardEvent) -> KeyEventResult + 'static,
    ) -> FocusKeySubscription {
        self.late_focus_key_handlers.add(handler)
    }

    /// Enables key and pressed-state diagnostics for this window. Normal
    /// event handling produces no such messages unless a listener is set.
    pub fn set_keyboard_event_debug_listener(&mut self, listener: impl Fn(&str) + 'static) {
        self.keyboard_event_debug_listener = Some(Box::new(listener));
    }

    pub fn clear_keyboard_event_debug_listener(&mut self) {
        self.keyboard_event_debug_listener = None;
    }

    /// Invokes an inherited action from a live element (Flutter's
    /// `Actions.invoke`), without sending key events to unrelated handlers.
    pub fn invoke_action_at<C: incular_widgets::CommandId>(
        &mut self,
        element: ElementId,
        intent: &incular_widgets::Intent<C>,
    ) -> Option<incular_widgets::ActionResult> {
        self.invoke_action_output_at(element, intent)
            .map(|output| output.result())
    }

    /// Invokes a mounted action, preserving the callback's optional output.
    pub fn invoke_action_output_at<C: incular_widgets::CommandId>(
        &mut self,
        element: ElementId,
        intent: &incular_widgets::Intent<C>,
    ) -> Option<incular_widgets::ActionOutput> {
        let output = self.tree.invoke_action_output_at(element, intent)?;
        if output.result() == incular_widgets::ActionResult::Handled {
            self.frame_requested = true;
        }
        Some(output)
    }

    /// Dispatches a portable key event and returns whether it was handled.
    pub fn dispatch_keyboard_event(&mut self, event: KeyboardEvent) -> bool {
        self.dispatch_keyboard_event_from(event, KeyboardInputSource::Physical)
    }

    /// Offers a key from the IME to the mounted focus route before native
    /// editing. An expired client consumes the packet without routing it.
    pub(crate) fn dispatch_ime_key(
        &mut self,
        client: TextInputClientId,
        event: KeyboardEvent,
    ) -> bool {
        self.adopt_external_focus_change();
        if self.active_flutter_editable_client() != Some(client) {
            return true;
        }
        let handled = self.dispatch_keyboard_event_from(event, KeyboardInputSource::Virtual);
        // A key listener can move focus even when it does not consume the key.
        // That does not give the old input connection a chance to edit.
        self.adopt_external_focus_change();
        handled || self.active_flutter_editable_client() != Some(client)
    }

    /// Dispatches one explicit key message without guessing a missing raw
    /// counterpart. Keys sent through the existing portable ingress keep
    /// their ordinary mirrored view.
    pub fn dispatch_key_message(&mut self, message: KeyMessage) -> bool {
        let source = KeyboardInputSource::Physical;
        match message {
            KeyMessage::Typed(event) => {
                self.dispatch_keyboard_event_parts(event, source, KeyMessageSource::Typed)
            }
            KeyMessage::Raw(mut raw) => {
                !self.legacy_raw_keyboard.prepare_raw(&mut raw)
                    || self.dispatch_keyboard_event_parts(
                        raw.portable().clone(),
                        source,
                        KeyMessageSource::Raw(&raw),
                    )
            }
            KeyMessage::TypedAndRaw { typed, mut raw } => {
                let message_source = if self.legacy_raw_keyboard.prepare_raw(&mut raw) {
                    KeyMessageSource::Paired(&raw)
                } else {
                    // The independently supplied modern packet remains valid.
                    KeyMessageSource::Typed
                };
                self.dispatch_keyboard_event_parts(typed, source, message_source)
            }
            KeyMessage::FlutterBatch { mut typed, mut raw } => {
                let skipped = raw
                    .as_mut()
                    .is_some_and(|raw| !self.legacy_raw_keyboard.prepare_raw(raw));
                if skipped {
                    raw = None;
                }
                let Some(last) = typed.pop() else {
                    return skipped || raw.is_some_and(|raw| self.dispatch_flutter_raw_only(&raw));
                };
                self.dispatch_keyboard_event_parts(
                    last.event,
                    source,
                    KeyMessageSource::FlutterBatch {
                        before: &typed,
                        raw: raw.as_ref(),
                        last_synthesized: last.synthesized,
                    },
                )
            }
        }
    }

    fn dispatch_flutter_raw_only(&mut self, raw: &incular_widgets::RawKeyEvent) -> bool {
        if !self.accept_supplied_raw(raw) {
            return true;
        }
        self.adopt_external_focus_change();
        self.notify_raw_key_routes(
            raw.portable(),
            incular_widgets::RawKeyDelivery::Supplied(raw),
        );
        let handled = match self.key_message_route {
            KeyMessageRoute::Focus => {
                self.tree.route_legacy_raw_key(self.focused, raw) == KeyEventResult::Handled
            }
            KeyMessageRoute::Disabled => false,
            KeyMessageRoute::Custom(_) => {
                self.dispatch_custom_key_message(KeyMessage::FlutterBatch {
                    typed: Vec::new(),
                    raw: Some(raw.clone()),
                })
            }
        };
        self.frame_requested |= handled;
        handled
    }

    pub(crate) fn dispatch_keyboard_event_from(
        &mut self,
        event: KeyboardEvent,
        source: KeyboardInputSource,
    ) -> bool {
        self.keyboard_traversal_left_view = false;
        let plain_tab = event.state.is_down()
            && event.code == Code::Tab
            && !event.modifiers.ctrl()
            && !event.modifiers.alt()
            && !event.modifiers.meta();
        let handled = self.dispatch_keyboard_event_parts(event, source, KeyMessageSource::Portable);
        self.keyboard_traversal_left_view &= plain_tab && !handled;
        handled
    }

    fn observe_hardware_key_state(&mut self, event: &KeyboardEvent) {
        if let Some(debug) = &self.keyboard_event_debug_listener {
            debug(&format!("KEYBOARD: Key event received: {event:?}"));
            debug(&format!(
                "KEYBOARD: Pressed state before processing the event: {:?}",
                self.hardware_keyboard
            ));
            let irregularity = self.hardware_keyboard.observe_checked(event);
            if let Some(irregularity) = irregularity {
                debug(&format!("KEYBOARD: ERROR: {irregularity:?}: {event:?}"));
            }
            debug(&format!(
                "KEYBOARD: Pressed state after processing the event: {:?}",
                self.hardware_keyboard
            ));
        } else {
            self.hardware_keyboard.observe(event);
        }
        self.track_keyboard_modifiers(event);
        // Widgets that show held modifiers (menu accelerator underlines)
        // rebuild when one is pressed or released.
        if matches!(
            event.code,
            Code::AltLeft
                | Code::AltRight
                | Code::ControlLeft
                | Code::ControlRight
                | Code::ShiftLeft
                | Code::ShiftRight
                | Code::MetaLeft
                | Code::MetaRight
        ) {
            self.frame_requested = true;
        }
        if event.state.is_down() {
            self.editing_diagnostics.key_down_received += 1;
        } else {
            self.editing_diagnostics.key_up_received += 1;
        }
    }

    fn dispatch_hardware_callbacks(
        &self,
        event: &KeyboardEvent,
        origin: HardwareKeyOrigin,
    ) -> bool {
        let hardware = self
            .hardware_key_handlers
            .dispatch_with_origin(event, origin);
        for failure in hardware.failures {
            let message = failure
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| failure.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("non-string hardware key handler panic");
            let reported = incular_core::ApplicationErrorHook::dispatch(
                &incular_core::FlutterErrorDetails::new(message)
                    .library("runtime")
                    .context(incular_core::ErrorDescription::new(
                        "while invoking a hardware key handler",
                    )),
            );
            if let Some(handler) = &self.hardware_key_error_handler {
                handler(HardwareKeyHandlerError {
                    event: event.clone(),
                    payload: failure,
                });
            } else if !reported {
                framework_fallback_error!(?event, %message, "hardware key handler failed");
            }
        }
        hardware.handled
    }

    fn accept_supplied_raw(&mut self, raw: &incular_widgets::RawKeyEvent) -> bool {
        match self.legacy_raw_keyboard.observe_checked(raw) {
            Ok(()) => true,
            Err(error) => {
                if let Some(debug) = &self.keyboard_event_debug_listener {
                    debug(&error.to_string());
                } else {
                    tracing::warn!(%error, "discarding malformed legacy key packet");
                }
                false
            }
        }
    }

    fn notify_raw_key_routes(
        &self,
        event: &KeyboardEvent,
        raw_delivery: incular_widgets::RawKeyDelivery<'_>,
    ) {
        self.raw_keyboard_listeners
            .dispatch(&self.tree, event, raw_delivery, |error| {
                self.report_raw_keyboard_error(error);
            });
    }

    fn dispatch_custom_key_message(&self, message: KeyMessage) -> bool {
        let KeyMessageRoute::Custom(callback) = &self.key_message_route else {
            return false;
        };
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(&message))) {
            Ok(handled) => handled,
            Err(payload) => {
                let detail = payload
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                    .unwrap_or("non-string key message handler panic");
                let reported = incular_core::ApplicationErrorHook::dispatch(
                    &incular_core::FlutterErrorDetails::new(detail)
                        .library("runtime")
                        .context(incular_core::ErrorDescription::new(
                            "while invoking a key message handler",
                        )),
                );
                if let Some(report) = &self.key_message_error_handler {
                    report(KeyMessageHandlerError { message, payload });
                } else if !reported {
                    framework_fallback_error!(?message, %detail, "key message handler failed");
                }
                false
            }
        }
    }

    fn dispatch_keyboard_event_parts(
        &mut self,
        event: KeyboardEvent,
        source: KeyboardInputSource,
        mut message_source: KeyMessageSource<'_>,
    ) -> bool {
        use incular_widgets::{RawKeyDelivery, RawKeyPlatformData};
        if let RawKeyDelivery::Supplied(raw) = message_source.raw_delivery()
            && !self.accept_supplied_raw(raw)
        {
            message_source = match message_source {
                KeyMessageSource::Raw(_) => return true,
                KeyMessageSource::Paired(_) => KeyMessageSource::Typed,
                KeyMessageSource::FlutterBatch {
                    before,
                    last_synthesized,
                    ..
                } => KeyMessageSource::FlutterBatch {
                    before,
                    raw: None,
                    last_synthesized,
                },
                other => other,
            };
        }
        let raw_delivery = message_source.raw_delivery();
        let virtual_android = matches!(
            raw_delivery,
            RawKeyDelivery::Supplied(raw)
                if matches!(raw.data(), Some(RawKeyPlatformData::Android(data)) if data.is_virtual_keyboard())
        );
        if source == KeyboardInputSource::Physical && !virtual_android {
            FocusHighlightManager::new().note_keyboard_input();
        }
        let raw_platform_only = matches!(
            message_source,
            KeyMessageSource::Raw(raw) if raw.data().is_some()
        );
        let engine_batch = match message_source {
            KeyMessageSource::FlutterBatch {
                before,
                last_synthesized,
                ..
            } => Some((before, last_synthesized)),
            _ => None,
        };
        if !raw_platform_only && engine_batch.is_none() {
            self.observe_hardware_key_state(&event);
        }

        // A FocusNode may be requested by application code or a FocusScopeNode
        // without going through runtime pointer/Tab handling. Adopt that
        // external selection before routing the event through retained parents.
        self.adopt_external_focus_change();
        self.notify_raw_key_routes(&event, raw_delivery);

        let mut hardware_handled = false;
        let mut corrections = if raw_platform_only {
            let corrections = self
                .legacy_raw_keyboard
                .modifier_corrections(&self.hardware_keyboard, &event);
            for correction in &corrections {
                self.observe_hardware_key_state(correction);
                hardware_handled |= self.dispatch_hardware_callbacks(
                    correction,
                    HardwareKeyOrigin::LegacyModifierReconciliation,
                );
            }
            self.observe_hardware_key_state(&event);
            corrections
        } else if let Some((before, _)) = engine_batch {
            let mut prefix = Vec::with_capacity(before.len());
            for key in before {
                self.observe_hardware_key_state(&key.event);
                let origin = if key.synthesized {
                    HardwareKeyOrigin::EngineSynthesized
                } else {
                    HardwareKeyOrigin::Supplied
                };
                hardware_handled |= self.dispatch_hardware_callbacks(&key.event, origin);
                prefix.push(key.event.clone());
            }
            self.observe_hardware_key_state(&event);
            prefix
        } else {
            Vec::new()
        };
        let origin = if engine_batch.is_some_and(|(_, synthesized)| synthesized) {
            HardwareKeyOrigin::EngineSynthesized
        } else {
            HardwareKeyOrigin::Supplied
        };
        hardware_handled |= self.dispatch_hardware_callbacks(&event, origin);
        let trailing = match message_source {
            KeyMessageSource::Raw(raw) => self
                .legacy_raw_keyboard
                .trailing_modifier_release(raw, &event),
            _ => None,
        };
        if let Some(release) = &trailing {
            self.observe_hardware_key_state(release);
            hardware_handled |= self.dispatch_hardware_callbacks(
                release,
                HardwareKeyOrigin::LegacyModifierReconciliation,
            );
        }
        if !matches!(self.key_message_route, KeyMessageRoute::Focus) {
            let mut handled = hardware_handled;
            if matches!(self.key_message_route, KeyMessageRoute::Custom(_)) {
                handled |= self.dispatch_custom_key_message(message_source.into_message(event));
            }
            self.frame_requested |= handled;
            return handled;
        }
        // A window-wide handler cannot suppress notification of the focused
        // keyboard scope. Both results gate fallback editing and traversal.
        // Flutter's implicit root scope receives focus-manager key stages
        // even when no application widget has input focus.
        let has_focus_root = self.tree.root().is_some();
        let last_typed = trailing.as_ref().map_or(&event, |release| {
            // Focus sees every typed transition before the original raw
            // payload, including a synthesized release after the down.
            corrections.push(event.clone());
            release
        });
        if has_focus_root
            && self
                .early_focus_key_handlers
                .dispatch(&corrections, last_typed)
                == KeyEventResult::Handled
        {
            self.frame_requested = true;
            return true;
        }
        // Match RawTooltip's early Escape handler: an open tooltip takes
        // precedence over the ancestor shortcut that would dismiss a route.
        if event.state.is_down()
            && event.key == incular_core::KeyboardKey::Named(incular_core::NamedKey::Escape)
            && self.tree.dismiss_tooltips_on_escape() > 0
        {
            self.frame_requested = true;
            return true;
        }
        let lock_modes = event.modifiers | self.hardware_keyboard.lock_modes_enabled();
        let focused_editor = self.focused.is_some_and(|id| self.tree.is_text_field(id));
        let platform = self.text_shortcut_platform;
        let held_locks = self.hardware_keyboard.lock_modes_enabled();
        let (focus_result, runtime_intent) = self.tree.route_keyboard_prioritizing_editor(
            self.focused,
            &corrections,
            last_typed.clone(),
            lock_modes,
            message_source.raw_delivery(),
            Some(&self.hardware_keyboard),
            |key| {
                focused_editor
                    && key.state.is_down()
                    && (crate::text_shortcuts::resolve(platform, key, key.modifiers | held_locks)
                        .is_some()
                        || (self.browser_text_input
                            && crate::text_shortcuts::delegates_to_web_editor(
                                platform,
                                key,
                                key.modifiers | held_locks,
                            )))
            },
        );
        let late_result = if has_focus_root && focus_result != KeyEventResult::Handled {
            self.late_focus_key_handlers
                .dispatch(&corrections, last_typed)
        } else {
            KeyEventResult::Ignored
        };
        match runtime_intent {
            Some(incular_widgets::RuntimeKeyIntent::DirectionalFocus(intent)) => {
                self.invoke_directional_focus(intent);
            }
            Some(incular_widgets::RuntimeKeyIntent::ExtendSelectionByCharacter(intent)) => {
                self.run_focused_text_motion_intent(TextIntent::ExtendByCharacter {
                    forward: intent.forward,
                    collapse: intent.collapse_selection,
                });
            }
            Some(incular_widgets::RuntimeKeyIntent::ExtendSelectionToNextWordBoundary(intent)) => {
                self.run_focused_text_motion_intent(TextIntent::ExtendToNextWordBoundary {
                    forward: intent.forward,
                    collapse: intent.collapse_selection,
                });
            }
            Some(incular_widgets::RuntimeKeyIntent::ExtendSelectionToLineBreak(intent)) => {
                self.run_focused_text_motion_intent(TextIntent::ExtendToLineBreak {
                    forward: intent.forward,
                    collapse: intent.collapse_selection,
                    continues_at_wrap: intent.continues_at_wrap,
                });
            }
            Some(incular_widgets::RuntimeKeyIntent::ExtendSelectionToDocumentBoundary(intent)) => {
                self.run_focused_text_motion_intent(TextIntent::ExtendToDocumentBoundary {
                    forward: intent.forward,
                    collapse: intent.collapse_selection,
                });
            }
            Some(incular_widgets::RuntimeKeyIntent::ExpandSelectionToDocumentBoundary(intent)) => {
                self.run_focused_text_motion_intent(TextIntent::ExpandToDocumentBoundary {
                    forward: intent.forward,
                });
            }
            None => {}
        }
        if hardware_handled
            || focus_result == KeyEventResult::Handled
            || late_result == KeyEventResult::Handled
        {
            self.frame_requested = true;
            return true;
        }
        if focus_result == KeyEventResult::SkipRemainingHandlers
            || late_result == KeyEventResult::SkipRemainingHandlers
        {
            self.frame_requested = true;
            return false;
        }
        // A trailing engine synthesis is part of Focus's ordered batch,
        // not a replacement for the supplied key's fallback action.
        let event = engine_batch
            .filter(|(_, last_synthesized)| *last_synthesized)
            .and_then(|(before, _)| before.iter().rev().find(|key| !key.synthesized))
            .map_or(event, |key| key.event.clone());
        if !event.state.is_down() {
            return false;
        }
        // Give a native desktop misspelling the keyboard context-menu
        // affordance as well as secondary pointer input. Existing shortcuts
        // and mobile/web text behavior have already had their normal path.
        if !cfg!(target_arch = "wasm32")
            && matches!(
                self.text_shortcut_platform,
                TextShortcutPlatform::Linux
                    | TextShortcutPlatform::Windows
                    | TextShortcutPlatform::MacOs
            )
            && [
                (
                    incular_core::NamedKey::ContextMenu,
                    incular_core::Modifiers::empty(),
                ),
                (incular_core::NamedKey::F10, incular_core::Modifiers::SHIFT),
            ]
            .into_iter()
            .any(|(key, modifiers)| {
                incular_widgets::SingleActivator::new(
                    incular_core::KeyboardKey::Named(key),
                    modifiers,
                )
                .accepts_with_lock_modes(&event, lock_modes)
            })
            && let Some(field) = self.focused
            && self
                .tree
                .text_controller(field)
                .and_then(|controller| controller.selection_if_set())
                .is_some_and(|selection| {
                    self.tree
                        .text_field_native_misspelling_at(field, selection.extent)
                })
            && self.show_spell_check_suggestions_toolbar(field)
        {
            return true;
        }
        let browser_owns_editing_chord = self.browser_text_input
            && self.focused.is_some_and(|id| self.tree.is_text_field(id))
            && crate::text_shortcuts::delegates_to_web_editor(
                self.text_shortcut_platform,
                &event,
                lock_modes,
            );
        // Compatibility packets simulate the framework key, not the
        // browser's edit. The shipped host submits the corresponding
        // portable keys to the retained editor to keep actual editing,
        // without routing a browser-owned chord to a default app action.
        if browser_owns_editing_chord && !matches!(message_source, KeyMessageSource::Portable) {
            return false;
        }
        // Flutter's editor-local disabling shortcut forwards the key to
        // the Apple text host rather than invoking a second local edit.
        // Native Incular shells without that handler keep their fallback.
        if self.flutter_text_input_binding.strong_count() != 0
            && self.focused.is_some_and(|id| self.tree.is_text_field(id))
            && crate::text_shortcuts::delegates_to_apple_ime(
                self.text_shortcut_platform,
                event.code,
                event.modifiers,
            )
        {
            return false;
        }
        if event.key == incular_core::KeyboardKey::Named(incular_core::NamedKey::Escape)
            && incular_widgets::SingleActivator::new(
                incular_core::KeyboardKey::Named(incular_core::NamedKey::Escape),
                incular_core::Modifiers::empty(),
            )
            .accepts_with_lock_modes(&event, lock_modes)
        {
            if let Some(field) = self.focused.filter(|id| self.tree.is_text_field(*id)) {
                match self.tree.dispatch_default_editor_dismiss(field) {
                    KeyEventResult::Handled => {
                        self.frame_requested = true;
                        return true;
                    }
                    KeyEventResult::SkipRemainingHandlers => return false,
                    KeyEventResult::Ignored => {}
                }
            }
            if self
                .tree
                .dismiss_transients(incular_widgets::TransientDismissReason::Escape)
                > 0
                || self.dismiss_mounted_modal_on_escape()
            {
                self.frame_requested = true;
                return true;
            }
        }
        if matches!(
            event.code,
            Code::ArrowUp | Code::ArrowDown | Code::ArrowLeft | Code::ArrowRight
        ) && let Some(focused) = self.focused
            && let Some(next) = self.tree.menu_directional_focus_target(focused, event.code)
        {
            self.set_focus(Some(next));
            return true;
        }
        // Activate the focused surface itself. Only menus delegate activation
        // from a focused descendant; nested editors retain their own keys.
        if matches!(event.code, Code::Enter | Code::NumpadEnter | Code::Space)
            && let Some(focused) = self.focused
            && let Some((owner, Some(action))) = self.tree.button_ancestor(focused)
            && (owner == focused || self.tree.is_menu_item_focus(focused))
            && {
                // Flutter `InkWell.activateOnIntent`: a confirmed splash at
                // the center.
                self.tree.button_ink(owner, ButtonInk::Activate);
                true
            }
            && self.activate_action(action)
        {
            return true;
        }
        // Flutter's NextFocusIntent/PreviousFocusIntent activators require
        // control, alt and meta to be released; Ctrl+Tab matches nothing.
        if event.code == Code::Tab
            && !event.modifiers.ctrl()
            && !event.modifiers.alt()
            && !event.modifiers.meta()
        {
            use incular_widgets::{
                NextFocusAction, NextFocusIntent, PreviousFocusAction, PreviousFocusIntent,
            };
            let result = if event.modifiers.shift() {
                PreviousFocusAction.to_key_event_result(
                    &PreviousFocusIntent,
                    PreviousFocusAction.invoke(self, &PreviousFocusIntent),
                )
            } else {
                NextFocusAction.to_key_event_result(
                    &NextFocusIntent,
                    NextFocusAction.invoke(self, &NextFocusIntent),
                )
            };
            return result == KeyEventResult::Handled;
        }
        let intent =
            crate::text_shortcuts::resolve(self.text_shortcut_platform, &event, lock_modes);
        if !browser_owns_editing_chord
            && let Some(focused) = self.focused.filter(|id| !self.tree.is_text_field(*id))
            && let Some(undo @ (TextIntent::Undo | TextIntent::Redo)) = intent
            && self.tree.value_undo_status_at(focused).is_some()
        {
            match self.override_default_text_action(focused, undo) {
                KeyEventResult::Handled => {
                    self.frame_requested = true;
                    return true;
                }
                KeyEventResult::SkipRemainingHandlers => return false,
                KeyEventResult::Ignored => {}
            }
            let direction = if matches!(undo, TextIntent::Undo) {
                UndoDirection::Undo
            } else {
                UndoDirection::Redo
            };
            if let Some(changed) = self.tree.dispatch_value_undo_at(focused, direction) {
                self.frame_requested |= changed;
                return true;
            }
        }
        if let Some(label) = self.focused.filter(|id| self.tree.is_selectable_text(*id)) {
            let handled = self.run_selectable_text_key(label, &event, lock_modes);
            self.frame_requested |= handled;
            return handled;
        }
        // Resolve an application action from the actual focused context,
        // not from a nearby editable. With no matching action, normal
        // focus navigation and editor fallback keep their existing order.
        if let Some(focused) = self.focused
            && let Some(intent) = intent
        {
            if !browser_owns_editing_chord {
                match self.override_default_text_action(focused, intent) {
                    KeyEventResult::Handled => {
                        self.frame_requested = true;
                        return true;
                    }
                    KeyEventResult::SkipRemainingHandlers => return false,
                    KeyEventResult::Ignored => {}
                }
            }
            if !self.tree.is_text_field(focused) {
                if self.run_custom_selectable_extension(focused, intent) {
                    self.frame_requested = true;
                    return true;
                }
                match intent {
                    TextIntent::SelectAll if self.tree.select_all_in_custom_surface(focused) => {
                        self.frame_requested = true;
                        return true;
                    }
                    TextIntent::Copy => {
                        if let Some(selected) = self.tree.copy_from_custom_surface(focused) {
                            if let Some(text) = selected {
                                self.set_clipboard_text(text);
                            }
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            if self.tree.is_selectable_region_focus(focused) {
                if let Some(handled) = self.run_selectable_region_keyboard_intent(focused, intent) {
                    self.frame_requested |= handled;
                    return handled;
                }
                let handled = match intent {
                    crate::text_shortcuts::TextIntent::SelectAll => {
                        self.select_all_in_selectable_region(focused)
                    }
                    crate::text_shortcuts::TextIntent::Copy => {
                        if let Some(text) = self
                            .tree
                            .selectable_text_selected_text(focused)
                            .filter(|text| !text.is_empty())
                        {
                            self.clipboard.set_text(text);
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                };
                if handled {
                    self.frame_requested = true;
                    return true;
                }
            }
        }
        // Text fields keep arrows and paging for their own editing, so the
        // default focus and scroll shortcuts only serve other focus targets.
        if self.focused.is_none_or(|id| !self.tree.is_text_field(id))
            && self.run_default_focus_key(&event)
        {
            self.frame_requested = true;
            return true;
        }
        let Some(field) = self.focused.filter(|id| self.tree.is_text_field(*id)) else {
            return false;
        };
        let Some(controller) = self.tree.text_controller(field) else {
            return false;
        };
        // The platform's default shortcut resolves to the focused editor.
        let previous = self.observed_editor_selection(field);
        let _notifications = previous
            .is_some()
            .then(|| controller.batch_user_edit_notifications());
        let Some(overlays) = self.run_text_field_key(field, &controller, &event, intent) else {
            return false;
        };
        self.report_editor_selection_delta(
            field,
            previous,
            incular_text::SelectionChangedCause::Keyboard,
        );
        if overlays == text_actions::ShortcutOverlays::HideAll {
            self.hide_text_field_overlays(field);
        }
        controller.reset_caret(self.input_now());
        self.frame_requested = true;
        true
    }
    /// Currently mounted undo client in this window, if its node has focus.
    /// Editors own their own history; otherwise the nearest value history
    /// bound to the focused subtree is the client.
    #[must_use]
    pub fn platform_undo_client(&self) -> Option<ElementId> {
        let focused = self.focused?;
        if self.tree.is_text_field(focused) {
            Some(focused)
        } else {
            self.tree
                .value_undo_status_at(focused)
                .map(|(owner, _, _)| owner)
        }
    }

    /// A system undo or redo acts on this window's focused history client.
    /// Returns whether it restored a value. Pending programmatic focus is
    /// resolved before dispatch, even when no frame has been drawn.
    pub fn handle_platform_undo(&mut self, direction: UndoDirection) -> bool {
        self.adopt_external_focus_change();
        self.undo_groups.advance_to(self.input_now());
        let Some(field) = self.focused else {
            return false;
        };
        if !self.tree.is_text_field(field) {
            let changed = self
                .tree
                .dispatch_value_undo_at(field, direction)
                .unwrap_or(false);
            self.frame_requested |= changed;
            return changed;
        }
        let Some(controller) = self.tree.text_controller(field) else {
            return false;
        };
        let intent = match direction {
            UndoDirection::Undo => TextIntent::Undo,
            UndoDirection::Redo => TextIntent::Redo,
        };
        let editable = self.tree.text_field_is_editable(field);
        if !self.run_text_intent(field, &controller, intent, editable) {
            return false;
        }
        self.hide_text_field_overlays(field);
        controller.reset_caret(self.input_now());
        self.frame_requested = true;
        true
    }

    /// Flutter's `WidgetsBinding` back gesture handlers: delivers one stage
    /// of a system predictive back gesture to one mounted current
    /// navigator and any explicit platform observers, and requests a frame
    /// so a route
    /// following the gesture repaints. Returns whether an observer follows
    /// the gesture. Incular has no system pop-route channel, so a commit
    /// nobody followed (`false`) is left to the host, which reports it as
    /// its ordinary back; Flutter falls back to `handlePopRoute`.
    pub fn handle_back_gesture(&mut self, event: BackGestureEvent) -> bool {
        let mounted = self.handle_mounted_predictive_back(event);
        let followed =
            incular_widgets::internal::dispatch_non_navigator_back_gesture(&event) || mounted;
        if followed {
            self.frame_requested = true;
        }
        followed
    }

    /// The Android embedder's full Back gesture contract. A commit with
    /// no interactive follower still performs one ordinary pop-route.
    pub fn handle_host_back_gesture(&mut self, event: BackGestureEvent) -> bool {
        self.handle_back_gesture(event)
            || (matches!(event, BackGestureEvent::Commit) && self.handle_pop_route())
    }

    /// The system back button (Android's back key or a committed back
    /// gesture), as Flutter handles it: the key goes to the focused widgets
    /// first (`LogicalKeyboardKey.goBack`, [`Code::BrowserBack`] here);
    /// unhandled, it becomes `popRoute`, which closes the topmost popup
    /// (Flutter's popup routes), then asks the mounted active navigator
    /// branches from the inside out before asking platform observers.
    /// Returns `false` when nothing used it; the host then leaves the app,
    /// as Flutter's `SystemNavigator.pop` does.
    pub fn handle_back_button(&mut self) -> bool {
        let key = |state| KeyboardEvent {
            state,
            key: incular_core::KeyboardKey::Named(incular_core::NamedKey::BrowserBack),
            code: Code::BrowserBack,
            ..KeyboardEvent::default()
        };
        self.adopt_external_focus_change();
        let handled = self
            .tree
            .dispatch_keyboard(self.focused, key(incular_core::KeyState::Down));
        let _ = self
            .tree
            .dispatch_keyboard(self.focused, key(incular_core::KeyState::Up));
        if handled {
            self.frame_requested = true;
            true
        } else {
            self.handle_pop_route()
        }
    }

    /// Handles the framework's pop-route request without a hardware key
    /// event. The host provides its own fallback when no route uses it.
    pub fn handle_pop_route(&mut self) -> bool {
        let handled = match self.begin_pop_route() {
            BackAttempt::Immediate(handled) => handled,
            BackAttempt::Deferred(future) => self.start_deferred_back(future),
        };
        if handled {
            self.frame_requested = true;
        }
        handled
    }

    pub(crate) fn begin_pop_route(&mut self) -> BackAttempt {
        if self.dismiss_transients(incular_widgets::TransientDismissReason::Back) {
            return BackAttempt::Immediate(true);
        }
        self.begin_mounted_back_button()
    }

    /// The active history reports availability on the iOS undo channel.
    /// Other target platforms do not send a status message.
    fn sync_undo_manager_state(&mut self) {
        let Some(focused) = self
            .focused
            .filter(|_| self.text_shortcut_platform == TextShortcutPlatform::Ios)
        else {
            self.reported_undo_state = None;
            return;
        };
        let (field, state, revision) = if self.tree.is_text_field(focused) {
            let Some(history) = self.ensure_text_history(focused) else {
                self.reported_undo_state = None;
                return;
            };
            (focused, history.status(), 0)
        } else if let Some((owner, value, revision)) = self.tree.value_undo_status_at(focused) {
            (
                owner,
                UndoHistoryState {
                    can_undo: value.can_undo,
                    can_redo: value.can_redo,
                },
                revision,
            )
        } else {
            self.reported_undo_state = None;
            return;
        };
        if self.reported_undo_state == Some((field, state, revision)) {
            return;
        }
        self.reported_undo_state = Some((field, state, revision));
        self.undo_manager_commands
            .push_back(UndoManagerCommand::SetUndoState {
                can_undo: state.can_undo,
                can_redo: state.can_redo,
            });
    }

    /// Whether the field hides its text (Flutter `obscureText`).
    fn text_field_obscured(&self, field: ElementId) -> bool {
        self.tree
            .text_field_input_geometry(field)
            .is_some_and(|snapshot| snapshot.obscure_text)
    }

    /// Flutter's `EditableText._userSelectionEnabled` with the default
    /// `enableInteractiveSelection`: `!readOnly || !obscureText`.
    fn text_field_pointer_selection_enabled(&self, field: ElementId) -> bool {
        self.tree
            .text_field_input_geometry(field)
            .is_none_or(|snapshot| !(snapshot.read_only && snapshot.obscure_text))
    }

    /// Flutter's `copySelection` gate: a collapsed selection or obscured text
    /// copies nothing and leaves the clipboard untouched.
    fn text_field_copy_allowed(
        &self,
        field: ElementId,
        controller: &TextEditingController,
    ) -> bool {
        !controller.selection().is_collapsed() && !self.text_field_obscured(field)
    }

    /// Flutter's `cutSelection` gate: read-only or obscured fields and collapsed
    /// selections leave both the clipboard and the text unchanged.
    fn cut_text_field_selection(
        &mut self,
        field: ElementId,
        controller: &TextEditingController,
    ) -> bool {
        if !self.tree.text_field_is_editable(field)
            || !self.text_field_copy_allowed(field, controller)
        {
            return false;
        }
        self.write_editor_clipboard(
            field,
            EditorClipboardOperation::Cut,
            controller.selected_text(),
        );
        controller.replace_selection("");
        true
    }

    fn insert_text(&mut self, text: &str) {
        let Some(field) = self.focused.filter(|id| self.tree.is_text_field(*id)) else {
            return;
        };
        if !self.tree.text_field_is_editable(field) {
            return;
        }
        if text.chars().any(char::is_control) {
            return;
        }
        if let Some(controller) = self.tree.text_controller(field) {
            let previous = self.observed_editor_selection(field);
            let _notifications = previous
                .is_some()
                .then(|| controller.batch_user_edit_notifications());
            controller.insert(text);
            self.report_editor_selection_delta(
                field,
                previous,
                incular_text::SelectionChangedCause::Keyboard,
            );
            self.editing_diagnostics.text_commits += 1;
            controller.reset_caret(self.input_now());
            self.frame_requested = true;
            // Flutter `updateEditingValue`: a text change, unlike a selection-only
            // update, closes the toolbar.
            self.hide_text_field_overlays(field);
        }
    }

    /// Handles the action chosen by a native keyboard. Multiline input
    /// arrives separately as editing state; a newline action is only its
    /// notification, not another edit.
    pub fn handle_text_input_action(&mut self, action: TextInputAction) -> bool {
        let Some(field) = self.focused.filter(|id| self.tree.is_text_field(*id)) else {
            return false;
        };
        let editable = self.tree.text_field_is_editable(field);
        if !editable {
            return false;
        }
        if action == TextInputAction::Newline && self.tree.is_multiline_text_field(field) {
            return true;
        }
        let handled = self.finish_text_editing(field, action);
        if handled {
            self.frame_requested = true;
        }
        handled
    }

    /// Flutter's `_finalizeEditing`. An explicit completion callback
    /// replaces the default composition and focus policy. Run submission
    /// before settling a blur so a synchronous refocus can cancel that blur.
    fn finish_text_editing(&mut self, field: ElementId, action: TextInputAction) -> bool {
        let should_move_focus = !matches!(
            action,
            TextInputAction::Unspecified
                | TextInputAction::None
                | TextInputAction::ContinueAction
                | TextInputAction::Join
                | TextInputAction::Route
                | TextInputAction::EmergencyCall
        );
        let will_submit = self.tree.text_field_has_submit(field);
        let mut requested_blur = false;
        let mut focus_node = None;
        if !self.tree.text_field_has_editing_complete(field) {
            if let Some(controller) = self.tree.text_controller(field) {
                controller.clear_composing();
            }
            if should_move_focus {
                match action {
                    TextInputAction::Next | TextInputAction::Previous => {
                        self.focus_next(action == TextInputAction::Previous);
                    }
                    _ => {
                        requested_blur = true;
                        focus_node = self.tree.focus_node_at(field);
                        if let Some(node) = &focus_node {
                            node.unfocus();
                        }
                    }
                }
            }
        }
        let mut callback_errors = Vec::new();
        let handled = self
            .tree
            .submit_text_field_with_errors(field, |error| callback_errors.push(error));
        for error in callback_errors {
            self.report_editing_callback_error(error);
        }
        if should_move_focus {
            let refocus_requested = focus_node.as_ref().is_some_and(|node| {
                node.has_pending_focus_request() && self.tree.can_request_focus(field)
            });
            self.adopt_external_focus_change();
            if requested_blur && self.focused == Some(field) && !refocus_requested {
                // An ordinary TextField may not supply a FocusNode. It
                // still releases focus after submission.
                self.set_focus(None);
            }
            if will_submit && self.focused == Some(field) {
                self.restart_submitted_text_input(field);
            }
        }
        handled
    }

    fn observed_editor_selection(&self, field: ElementId) -> Option<EditorSelectionSnapshot> {
        if !self.tree.observes_text_selection_changes(field)
            && !(self.focused == Some(field)
                && !self.focused_selection_overlay_ready.get()
                && self.tree.text_field_builder_disables_selection(field))
        {
            return None;
        }
        let controller = self.tree.text_controller(field)?;
        Some((
            controller.selection_if_set(),
            controller.caret_affinity(),
            controller.selection_is_directional(),
            controller.projected_flutter_selection(),
        ))
    }

    fn report_editor_selection_delta(
        &self,
        field: ElementId,
        previous: Option<EditorSelectionSnapshot>,
        cause: incular_text::SelectionChangedCause,
    ) {
        if let Some(previous) = previous
            && let Some(current) = self.observed_editor_selection(field)
            && current != previous
            && let Some(selection) = current.0
        {
            if self.focused == Some(field) {
                self.focused_selection_overlay_ready.set(true);
            }
            self.report_text_selection_changed(field, selection, cause);
        }
    }

    fn report_text_selection_changed(
        &self,
        field: ElementId,
        selection: TextSelection,
        cause: incular_text::SelectionChangedCause,
    ) {
        self.tree
            .dispatch_text_selection_changed(field, selection, cause, |error| {
                self.report_editing_callback_error(error);
            });
    }

    fn report_editing_callback_error(&self, error: incular_widgets::TextEditingCallbackError) {
        let reported = incular_core::ApplicationErrorHook::dispatch(
            &incular_core::FlutterErrorDetails::new(error.message.clone())
                .library("runtime")
                .context(incular_core::ErrorDescription::new(
                    "while invoking an editable text callback",
                )),
        );
        if !reported && self.editing_error_observers.is_empty() {
            framework_fallback_error!(callback = ?error.callback, message = %error.message, "editable text callback failed");
        }
        for observer in &self.editing_error_observers {
            observer(&error);
        }
    }

    fn flush_text_editing_callback_errors(&self) {
        for error in self.tree.take_text_editing_callback_errors() {
            self.report_editing_callback_error(error);
        }
    }

    pub(crate) fn dispatch_flutter_keyboard_content(
        &self,
        content: incular_platform::KeyboardInsertedContent,
    ) -> bool {
        let Some(connection) = self.text_input_client else {
            return false;
        };
        self.tree
            .dispatch_keyboard_content(connection.target, content, |error| {
                self.report_editing_callback_error(error);
            })
    }

    pub(crate) fn dispatch_flutter_text_selector(&mut self, selector: &str) {
        use crate::text_shortcuts::{SelectorIntent, macos_selector};
        let Some(active) = self.text_input_client else {
            return;
        };
        let Some(field) = self.focused.filter(|id| *id == active.target) else {
            return;
        };
        let Some(intent) = macos_selector(selector) else {
            return;
        };
        match intent {
            SelectorIntent::NextFocus => {
                self.next_focus();
            }
            SelectorIntent::PreviousFocus => {
                self.previous_focus();
            }
            SelectorIntent::Dismiss => {
                self.dismiss_transients(incular_widgets::TransientDismissReason::Escape);
            }
            SelectorIntent::Edit(intent) => {
                let overridden = self.override_default_text_action(field, intent);
                if overridden != KeyEventResult::Ignored {
                    self.frame_requested |= overridden == KeyEventResult::Handled;
                    return;
                }
                self.undo_groups.advance_to(self.input_now());
                let Some(controller) = self.tree.text_controller(field) else {
                    return;
                };
                let editable = self.tree.text_field_is_editable(field);
                if let Some(overlays) =
                    self.run_text_shortcut_intent(field, &controller, intent, editable)
                {
                    if overlays == text_actions::ShortcutOverlays::HideAll {
                        self.hide_text_field_overlays(field);
                    }
                    controller.reset_caret(self.input_now());
                    self.frame_requested = true;
                }
            }
        }
    }

    pub(crate) fn dispatch_flutter_app_private_command(
        &self,
        action: &str,
        data: &serde_json::Map<String, serde_json::Value>,
    ) {
        if let Some(connection) = self.text_input_client {
            self.tree
                .dispatch_app_private_command(connection.target, action, data, |error| {
                    self.report_editing_callback_error(error);
                });
        }
    }

    fn restart_submitted_text_input(&mut self, field: ElementId) {
        let Some(old) = self
            .text_input_client
            .filter(|connection| connection.target == field)
        else {
            return;
        };
        // Switch client generations without requesting Hide between them.
        // A late close from the old attachment cannot close the replacement.
        self.text_input_client = None;
        self.text_input_commands
            .push_back(TextInputCommand::Clear { client: old.client });
        self.sync_text_input_client();
    }

    /// Drops the open composition, clearing the owner's stale preedit.
    /// Single cleanup path: the owner's own controller is the only
    /// writer, so cleanup never lands in another editor. Clearing an
    /// unset preedit notifies nothing.
    fn cancel_ime_composition(&mut self) {
        let owner = self.ime_composition.take();
        if let Some(owner) = owner {
            owner.controller.clear_preedit();
        }
    }

    /// Whether the retained owner still names the live editing target:
    /// the focused field, with the same controller identity, still
    /// editable. Anything else means the composition's client is gone.
    fn ime_owner_current(&self) -> bool {
        self.ime_composition.as_ref().is_some_and(|owner| {
            self.focused == Some(owner.field)
                && self.tree.is_text_field(owner.field)
                && self.tree.text_field_is_editable(owner.field)
                && self
                    .tree
                    .text_controller(owner.field)
                    .is_some_and(|current| current == owner.controller)
        })
    }

    fn ime_focused_target(&self) -> Option<ImeCompositionOwner> {
        let field = self
            .focused
            .filter(|id| self.tree.text_field_is_editable(*id))?;
        Some(ImeCompositionOwner {
            field,
            controller: self.tree.text_controller(field)?,
        })
    }

    pub(crate) fn active_flutter_text_input_client(&self) -> Option<TextInputClientId> {
        let active = self.text_input_client?;
        (self.focused == Some(active.target) && self.tree.is_text_field(active.target))
            .then_some(active.client)
    }

    pub(crate) fn active_flutter_editable_client(&self) -> Option<TextInputClientId> {
        let active = self.text_input_client?;
        (self.focused == Some(active.target) && self.tree.text_field_is_editable(active.target))
            .then_some(active.client)
    }

    fn validate_ime_composition(&mut self) {
        if !self.ime_owner_current() {
            self.cancel_ime_composition();
        }
    }

    /// Routes one native IME event. An owner that no longer validates
    /// (focus moved off-path, controller replaced, field unmounted or
    /// no longer editable) is cancelled before routing, so its preedit
    /// clears on its own controller and is never committed elsewhere.
    /// Owned events address the owner; only ownerless Commits fall back
    /// to the focused field, and only ownerless Preedits adopt a target.
    fn handle_ime(&mut self, event: ImeEvent) {
        self.editing_diagnostics.ime_events += 1;
        if let ImeEvent::ReadOnlySelection {
            client,
            base,
            extent,
        } = event
        {
            self.apply_browser_read_only_selection(client, base, extent);
            return;
        }
        self.validate_ime_composition();
        let target = match &event {
            ImeEvent::Preedit { .. } => {
                if self.ime_composition.is_none() {
                    self.ime_composition = self.ime_focused_target();
                }
                self.ime_composition
                    .as_ref()
                    .map(|owner| owner.controller.clone())
            }
            ImeEvent::Commit(_) => self
                .ime_composition
                .take()
                .or_else(|| self.ime_focused_target())
                .map(|owner| owner.controller),
            ImeEvent::End => self.ime_composition.take().map(|owner| owner.controller),
            ImeEvent::ReadOnlySelection { .. } => unreachable!("read-only selection handled above"),
        };
        let Some(controller) = target else {
            return;
        };
        match event {
            ImeEvent::Preedit { text, selection } => {
                controller.set_preedit(
                    text,
                    selection.map(|(start, end)| TextRange::new(start, end)),
                );
            }
            ImeEvent::Commit(text) => {
                // Ownerless commit policy: without a session or client
                // identity, a late Commit after focus changes cannot be
                // distinguished from a legitimate direct commit, so it
                // applies to the focused editable field. This is a routing
                // policy, not stale-commit protection.
                controller.commit_preedit(&text);
            }
            ImeEvent::End => {
                controller.clear_preedit();
            }
            ImeEvent::ReadOnlySelection { .. } => unreachable!("read-only selection handled above"),
        }
        controller.reset_caret(self.input_now());
        self.frame_requested = true;
    }

    fn apply_browser_read_only_selection(&mut self, client: u64, base: usize, extent: usize) {
        if !self.browser_text_input
            || self
                .active_flutter_text_input_client()
                .map(TextInputClientId::get)
                != Some(client)
        {
            return;
        }
        let Some(field) = self
            .focused
            .filter(|&field| self.tree.text_field_is_read_only(field))
        else {
            return;
        };
        let Some(controller) = self.tree.text_controller(field) else {
            return;
        };
        let mut value = controller.value();
        let affinity = controller.caret_affinity();
        let Some((selection, split)) =
            incular_text::project_flutter_selection(&value.text, base, extent, affinity)
        else {
            return;
        };
        value.selection = selection;
        self.apply_editor_input_value(
            ImeCompositionOwner { field, controller },
            value,
            Some(crate::flutter_text_input::FlutterFullEditingMetadata {
                affinity,
                directional: false,
                raw_utf16_selection: split.then_some((base, extent)),
                unset_selection: false,
            }),
            false,
            false,
        );
    }

    /// Selects the browser text-input contract for a platform embedder.
    /// The WASM host uses this automatically. Read-only clients remain
    /// attached for selection; text and composing edits are still blocked.
    pub fn set_browser_text_input(&mut self, browser: bool) {
        if browser {
            self.retire_focused_password_echo();
        }
        if self.browser_text_input != browser {
            self.browser_text_input = browser;
            if browser {
                self.retire_system_context_menu_for_host_change();
            }
            self.sync_text_input_client();
        }
    }

    fn can_attach_text_input(&self, target: ElementId) -> bool {
        // macOS selectors and the web need a connection even for
        // read-only selection and traversal; other native targets do not.
        self.tree.text_field_is_editable(target)
            || ((self.browser_text_input
                || self.text_shortcut_platform == TextShortcutPlatform::MacOs)
                && self.tree.text_field_is_read_only(target))
    }

    /// Delivers a whole editor value directly to a mounted editable, even
    /// when it has no focus or input connection (as with autofill). Unlike
    /// [Self::user_update_editable_value], this never requests focus.
    /// The selection and composing offsets are Rust string byte offsets.
    /// Returns false for a stale, non-editor or input-ineligible target.
    pub fn update_editable_value(
        &mut self,
        target: ElementId,
        mut value: incular_text::TextEditingValue,
    ) -> bool {
        if !self.can_attach_text_input(target) {
            return false;
        }
        let Some(controller) = self.tree.text_controller(target) else {
            return false;
        };
        if self.tree.text_field_is_read_only(target) {
            value = controller.with_value(|old| incular_text::TextEditingValue {
                selection: value.selection,
                ..old.clone()
            });
        }
        value.selection = value.selection.clamp_to(&value.text);
        value.composing = value.composing.map(|range| range.clamp_to(&value.text));
        let had_preedit = self
            .ime_composition
            .as_ref()
            .is_some_and(|owner| owner.field == target);
        if had_preedit {
            self.cancel_ime_composition();
        }
        self.apply_editor_input_value(
            ImeCompositionOwner {
                field: target,
                controller,
            },
            value,
            Some(crate::flutter_text_input::FlutterFullEditingMetadata {
                affinity: incular_text::TextAffinity::Downstream,
                directional: false,
                raw_utf16_selection: None,
                unset_selection: false,
            }),
            false,
            had_preedit,
        );
        true
    }

    /// Routes an input method's whole editing state to the focused field.
    /// The state becomes the last one the platform knows, so the next
    /// [`TextInputCommand::Update`] goes out only when local editing changed it.
    pub fn handle_text_editing_state(&mut self, state: TextInputState) {
        self.handle_text_editing_state_with_metadata(state, None, self.handwriting);
    }

    pub(crate) fn handle_text_editing_state_with_metadata(
        &mut self,
        state: TextInputState,
        metadata: Option<crate::flutter_text_input::FlutterFullEditingMetadata>,
        scribble_in_progress: bool,
    ) {
        self.editing_diagnostics.ime_events += 1;
        if self.browser_text_input
            && let Some(field) = self
                .focused
                .filter(|&field| self.tree.text_field_is_read_only(field))
            && let Some(controller) = self.tree.text_controller(field)
        {
            // Incoming text and composition are not authoritative. Project
            // any raw UTF-16 selection against the original document rather
            // than reusing byte offsets derived from the engine proposal.
            let mut value = controller.value();
            let mut metadata = metadata;
            value.selection = if let Some(wire) = metadata.as_mut() {
                if wire.unset_selection {
                    TextSelection::collapsed(value.text.len())
                } else {
                    let offsets = wire.raw_utf16_selection.or_else(|| {
                        Some((
                            state
                                .text
                                .get(..state.selection_start)?
                                .encode_utf16()
                                .count(),
                            state
                                .text
                                .get(..state.selection_end)?
                                .encode_utf16()
                                .count(),
                        ))
                    });
                    let Some((base, extent)) = offsets else {
                        return;
                    };
                    let Some((selection, split)) = incular_text::project_flutter_selection(
                        &value.text,
                        base,
                        extent,
                        wire.affinity,
                    ) else {
                        return;
                    };
                    wire.raw_utf16_selection = split.then_some((base, extent));
                    selection
                }
            } else {
                TextSelection::new(state.selection_start, state.selection_end).clamp_to(&value.text)
            };
            self.apply_editor_input_value(
                ImeCompositionOwner { field, controller },
                value,
                metadata,
                false,
                false,
            );
            return;
        }
        let had_preedit = self.ime_composition.is_some();
        self.cancel_ime_composition();
        let Some(owner) = self.ime_focused_target() else {
            return;
        };
        let mut value = incular_text::TextEditingValue::new(&*state.text);
        value.selection =
            TextSelection::new(state.selection_start, state.selection_end).clamp_to(&value.text);
        value.composing = state
            .composing
            .map(|(start, end)| incular_text::TextRange::new(start, end).clamp_to(&value.text));
        self.apply_editor_input_value(owner, value, metadata, scribble_in_progress, had_preedit);
    }

    fn apply_editor_input_value(
        &mut self,
        owner: ImeCompositionOwner,
        mut value: incular_text::TextEditingValue,
        metadata: Option<crate::flutter_text_input::FlutterFullEditingMetadata>,
        scribble_in_progress: bool,
        had_preedit: bool,
    ) {
        let controller = owner.controller;
        // Flutter `updateEditingValue`: a change of text or composing range hides
        // the toolbar; a selection-only change does not.
        let text_changed = controller.with_value(|current| {
            current.text != value.text || current.composing != value.composing
        });
        let echo_insertion = (text_changed
            && !had_preedit
            && !scribble_in_progress
            && self.password_echo_allowed()
            && self
                .text_input_client
                .is_some_and(|client| client.target == owner.field)
            && self.text_field_obscured(owner.field))
        .then(|| controller.with_value(|current| password_echo_insertion(current, &value)))
        .flatten();
        let previous_selection = self.observed_editor_selection(owner.field);
        let _notifications = previous_selection
            .is_some()
            .then(|| controller.batch_user_edit_notifications());
        let refresh_caret = if let Some(metadata) = metadata {
            // Flutter compares the UTF-16 origin. Two distinct offsets may
            // project to the same byte, and an affinity change can move that
            // projection without changing the actual origin.
            let existing = controller.projected_flutter_selection();
            let incoming = metadata.raw_utf16_selection;
            let keep_affinity = controller.with_value(|current| {
                current.text == value.text
                    && current.selection.is_collapsed() == value.selection.is_collapsed()
                    && match (existing, incoming) {
                        (None, None) => current.selection.start() == value.selection.start(),
                        (old, new) => {
                            let start_utf16 = |pair: Option<(usize, usize)>, byte: usize| {
                                pair.map_or_else(
                                    || current.text[..byte].encode_utf16().count(),
                                    |(base, extent)| base.min(extent),
                                )
                            };
                            start_utf16(old, current.selection.start())
                                == start_utf16(new, value.selection.start())
                        }
                    }
            });
            let affinity = if keep_affinity {
                controller.caret_affinity()
            } else {
                metadata.affinity
            };
            if affinity != metadata.affinity
                && value.selection.is_collapsed()
                && let Some((units, _)) = incoming
                && let Some((byte, _)) =
                    incular_text::project_flutter_caret(&value.text, units, affinity)
            {
                value.selection = TextSelection::collapsed(byte);
            }
            let before = controller.revisions();
            if metadata.unset_selection {
                controller.apply_focused_platform_value_with_unset_selection(value.clone());
            } else {
                controller.apply_platform_editing_value_with_utf16_selection(
                    value.clone(),
                    true,
                    affinity,
                    metadata.directional,
                    incoming,
                );
            }
            // A formatter may reject a text change. Still publish the
            // corrected state to the IME in that case.
            had_preedit || text_changed || controller.revisions() != before
        } else {
            if let Some(delta) = controller.with_value(|current| {
                (current != &value)
                    .then(|| incular_text::TextEditingDelta::between(&current.text, &value))
            }) {
                controller.apply_delta(&delta);
            }
            true
        };
        if text_changed {
            let echo = echo_insertion
                .filter(|_| {
                    controller.with_value(|current| {
                        current.text == value.text && current.composing.is_none()
                    })
                })
                .and_then(|at| {
                    self.input_now()
                        .checked_add(PASSWORD_ECHO_TICK * PASSWORD_ECHO_TICKS)
                        .map(|end| (at, end))
                });
            if self.briefly_show_password {
                self.frame_requested |= self.tree.set_text_field_password_echo(owner.field, echo);
            }
            self.hide_text_field_overlays(owner.field);
        }
        if self
            .text_input_client
            .is_some_and(|client| client.target == owner.field)
        {
            self.record_remote_input(TextInputState {
                selection_start: value.selection.base,
                selection_end: value.selection.extent,
                composing: value.composing.map(|range| (range.start, range.end)),
                text: value.text.into(),
            });
        }
        let handwriting_selection = scribble_in_progress && !text_changed && refresh_caret;
        if handwriting_selection {
            // Flutter treats this like a selection gesture, not a key, so
            // it can ask the already attached control to show again.
            self.text_input_show_requested = true;
        }
        if previous_selection.is_some() {
            let cause = if handwriting_selection {
                incular_text::SelectionChangedCause::StylusHandwriting
            } else if self.has_floating_caret_for(owner.field) {
                incular_text::SelectionChangedCause::ForcePress
            } else {
                incular_text::SelectionChangedCause::Keyboard
            };
            self.report_editor_selection_delta(owner.field, previous_selection, cause);
        }
        if refresh_caret {
            controller.reset_caret(self.input_now());
            self.frame_requested = true;
        }
        drop(_notifications);
        self.flush_text_editing_callback_errors();
    }
    pub fn run_frame(
        &mut self,
        constraints: Constraints,
    ) -> Result<(DisplayList, FrameStats), TreeError> {
        self.run_frame_at(constraints, incular_core::time::now())
    }
    /// Reserves one warm-up begin/draw pair on this UI thread. Duplicate
    /// requests and requests during an active frame are ignored.
    ///
    /// The next ordinary runtime frame drives both phases automatically.
    /// A host with separate turns can instead call the begin and draw
    /// methods directly. Prioritized UI tasks wait until draw completes.
    pub fn schedule_warm_up_frame(&mut self) -> bool {
        if self.warm_up_frame.is_some() {
            return false;
        }
        self.warm_up_frame = incular_animation::scheduler::WarmUpFrame::reserve();
        self.warm_up_packet_lock |= self.warm_up_frame.is_some();
        self.warm_up_frame.is_some()
    }

    /// Starts the reserved warm-up frame's transient callbacks once.
    pub fn begin_warm_up_frame_at(&mut self, now: Instant) -> bool {
        self.warm_up_frame
            .as_mut()
            .is_some_and(|frame| frame.begin(now))
    }

    /// Drains microtasks, then builds, lays out, paints, and finishes a
    /// warm-up frame that has begun. Returns None before its begin phase.
    pub fn draw_warm_up_frame(
        &mut self,
        constraints: Constraints,
    ) -> Result<Option<(DisplayList, FrameStats)>, TreeError> {
        let Some(now) = self
            .warm_up_frame
            .as_ref()
            .and_then(|frame| frame.began_at())
        else {
            return Ok(None);
        };
        let frame = self.warm_up_frame.take().expect("begun warm-up frame");
        let result = self.run_frame_mode(constraints, now, true);
        match result {
            Ok((list, mut stats)) => {
                frame.complete();
                self.replay_warm_up_packets();
                stats.requested_another_frame = self.frame_requested();
                Ok(Some((list, stats)))
            }
            Err(error) => Err(error),
        }
    }

    /// Lays out and paints one configured host view. Tight view bounds
    /// determine the view size directly; loose bounds use the measured
    /// retained content. The physical size is scaled and clamped separately.
    pub fn run_configured_view_frame_at(
        &mut self,
        configuration: ViewConfiguration,
        now: Instant,
    ) -> Result<(DisplayList, FrameStats, ViewFrameGeometry), TreeError> {
        let constraints = configuration.logical_constraints();
        let (list, stats) = self.run_frame_at(constraints, now)?;
        let fixed_size = constraints.min_width() == constraints.max_width()
            && constraints.min_height() == constraints.max_height();
        // No child geometry read is needed to size a tight view.
        let child_size = (!fixed_size)
            .then(|| self.tree.root_layout_size())
            .flatten();
        let logical_size = child_size.unwrap_or_else(|| constraints.smallest());
        Ok((
            list,
            stats,
            ViewFrameGeometry {
                logical_size,
                physical_size: configuration.to_physical_size(logical_size),
                used_child_size: child_size.is_some(),
            },
        ))
    }

    /// Deterministic frame entry point used by animation tests and embedders
    /// with an existing monotonic clock.
    pub fn run_frame_at(
        &mut self,
        constraints: Constraints,
        now: Instant,
    ) -> Result<(DisplayList, FrameStats), TreeError> {
        if self.warm_up_frame.is_some() {
            self.begin_warm_up_frame_at(now);
            return self
                .draw_warm_up_frame(constraints)
                .map(|frame| frame.expect("warm-up frame starts before draw"));
        }
        if self.defer_native_frame_during_warm_up() {
            return Err(TreeError::WarmUpFrameInProgress);
        }
        self.dispatch_standalone_platform_menu_intents();
        self.cancel_stale_navigation_presses();
        let (list, mut stats) = self.run_frame_mode(constraints, now, false)?;
        // A failed warm-up keeps its input until a successful layout rather
        // than replaying against a tree that has not finished rebuilding.
        if self.warm_up_packet_lock {
            self.replay_warm_up_packets();
            stats.requested_another_frame = self.frame_requested();
        }
        Ok((list, stats))
    }

    /// Consumes a colliding host redraw without losing its demand. Repeated
    /// collisions coalesce, and [Self::frame_requested] exposes the retry
    /// only after the warm-up owner's draw releases the reservation.
    pub(crate) fn defer_native_frame_during_warm_up(&mut self) -> bool {
        if !incular_animation::scheduler::warm_up_frame_pending() {
            return false;
        }
        self.frame_requested = true;
        true
    }

    fn run_frame_mode(
        &mut self,
        constraints: Constraints,
        now: Instant,
        warm_up: bool,
    ) -> Result<(DisplayList, FrameStats), TreeError> {
        #[cfg(not(target_arch = "wasm32"))]
        let _file_image_scope = self.file_image_worker.enter();
        self.hover_press_hit = None;
        let message_guard = tracing::info_span!("incular.messages").entered();
        let message_span = profiling::PhaseSpan::start();
        // Writes made during the previous build invalidate their dependents
        // now, so they rebuild in this frame.
        crate::environment::flush_deferred_invalidations();
        self.undo_groups.advance_to(now);
        self.sync_mounted_text_histories();
        if !warm_up {
            self.tree.set_scroll_drag_frame_time(now);
            self.touch_resampling.sample(now);
            self.dispatch_sampled_touch();
            self.process_runtime_work_at(now);
            if self.lifecycle != ApplicationLifecycle::Suspended {
                // Ordinary prioritized tasks yield between frames.
                let _ = incular_animation::scheduler::run_one_scheduled_task();
            }
            // System font notices wait until the next frame. Mark affected
            // render objects before transient callbacks, not at receipt.
            self.tree.apply_system_font_change();
            incular_animation::scheduler::begin_frame(now);
        }
        incular_animation::scheduler::flush_frame_microtasks();
        // The controllers that builds read tick here too, so their new values
        // build in this frame rather than the next.
        self.tree.tick_animations(now);
        // Scroll tickers are transient callbacks too. Complete the last
        // tick against the live position before a same-frame rebuild can
        // detach its viewport, and let listeners invalidate this build.
        // A held scrollbar track can start a page animation exactly at its
        // press deadline. Admit it before stepping scroll drivers so this
        // frame, not the next refresh, supplies its first timestamp.
        let scrollbar_press_live = self.tree.pump_explicit_scrollbar_track_press(now);
        let animations_disabled = self.environment.borrow().animations_disabled();
        let fling_live = self.tree.pump_scroll_flings(now, animations_disabled)
            | self.pump_editable_scroll_fling(now, animations_disabled);
        let selection_scroll_move = if warm_up {
            None
        } else {
            self.pump_selection_edge_scroll(now)
        };
        // Deadline callbacks can invalidate widgets. Deliver them before
        // rebuilding so a stationary press shows a tooltip on the due frame.
        let gesture_timers_live = self.tree.pump_gesture_timers(now);
        self.dispatch_semantics_debugger_actions();
        let tooltip_timers_live = self.tree.pump_tooltip_timers(now);
        self.flush_text_editing_callback_errors();
        let (runtime_messages, build_span) = message_span.lap();
        drop(message_guard);
        let _auxiliary_views = self
            .default_auxiliary_host
            .as_ref()
            .map(|host| host.enter_frame());
        let before = self.tree.diagnostics();
        // Flutter settles queued requests for existing attachments before
        // build moves their contexts. A retained GlobalKey move can then
        // carry that focus to the new scope.
        self.settle_scope_autofocus(true);
        let focused_at_start = self.focused;
        let mut updated = 0;
        // A phase decision lasts only until the next callback: toolbar
        // synchronization may enqueue builders even with no widget updates.
        let enter_build = || {
            tracing::info_span!("incular.build", elements_updated = tracing::field::Empty).entered()
        };
        let mut build_guard = (!self.order.is_empty()).then(enter_build);
        if build_guard.is_some() {
            while let Some(id) = self.order.pop_front() {
                if let Some(widget) = self.pending.remove(&id)
                    && self.tree.element_exists(id)
                {
                    self.tree.update(id, widget)?;
                    updated += 1;
                }
            }
        }
        // A controller jump is already reflected in the laid-out editor's
        // scroll offset. Invalidate its portal before draining builders so
        // stale toolbar paint cannot flash in the first scrolled frame.
        let editor_toolbar_hidden_before_layout = self.sync_editable_toolbar_viewport();
        if self.reactive.borrow().has_work() {
            build_guard.get_or_insert_with(enter_build);
            crate::reactive::begin_flush();
            loop {
                while let Some((root, node)) = { self.reactive.borrow_mut().take_node() } {
                    node.run(root, &|consumer| self.tree.is_consumer_dirty(consumer));
                }
                while let Some(id) = { self.reactive.borrow_mut().take() } {
                    if self.tree.element_exists(id) && self.builders.contains_key(&id) {
                        #[cfg(feature = "devtools")]
                        for cause in self.reactive.borrow_mut().take_causes(id) {
                            self.tree.note_invalidation(id, cause);
                        }
                        self.rebuild_from_builder(id)?;
                        updated += 1;
                    }
                }
                if !self.reactive.borrow().has_work() {
                    break;
                }
            }
        }
        drop(build_guard);
        // An editor added under a LayoutBuilder is not mounted yet. Defer
        // retiring the old focus/client until this frame's layout can mount
        // the replacement, then resolve it normally or clear it that frame.
        let awaiting_editor = self.focused.filter(|id| {
            !self.tree.element_exists(*id)
                && self.primary_focus_node.is_some()
                && self.focused_selection_lease.is_some()
        });
        // `FocusNode::request_focus` / `unfocus` from application code (a
        // callback, a timer, a build) take effect on the next frame.
        if awaiting_editor.is_none() {
            self.adopt_external_focus_change();
        }
        self.forget_unmounted(awaiting_editor);
        self.reconcile_focus_and_selection_captures(awaiting_editor.is_some());
        if awaiting_editor.is_none() {
            self.validate_ime_composition();
        }
        self.prune_handlers();
        let (build, layout_span) = build_span.lap();
        let text_long_press_live = self.pump_text_long_press(now);
        let focus_attachments_before_layout = self.tree.pending_focus_attachment_revision();
        let active_password_echo = self
            .focused
            .filter(|&editor| self.tree.text_field_password_deadline(editor).is_some());
        if let Some(editor) = active_password_echo
            && self
                .tree
                .text_field_password_deadline(editor)
                .is_some_and(|deadline| deadline <= now)
        {
            self.retire_focused_password_echo();
        }
        // A handle released since the last frame must stop size-dependent
        // painter semantics before layout can rerun those callbacks.
        self.sync_semantics_activation();
        self.tree.layout_for_frame(constraints)?;
        if let Some((sample, actual)) = selection_scroll_move {
            self.refresh_scrolled_selection(sample, actual);
        }
        let layout = layout_span.elapsed_us();
        // Use this frame's viewport metrics, including on the first attached
        // frame. Paint-only fade invalidation still precedes painting.
        let (scrollbar_live, scrollbar_fade_deadline) = self.tree.pump_scrollbar_fade_demand(now);
        self.scrollbar_fade_deadline = scrollbar_fade_deadline;
        for (action, handler) in self.tree.take_pending_handlers() {
            self.handlers_stale = true;
            self.handlers.insert(action, handler);
        }
        // Lazy viewport expiry occurs during layout, after the ordinary dirty
        // queue drain above. Release those builder subscriptions and callbacks
        // in the same frame rather than retaining one stale cache generation.
        self.forget_unmounted(None);
        self.reconcile_focus_and_selection_captures(false);
        self.validate_ime_composition();
        if let Some(retired) = awaiting_editor {
            self.text_histories.remove(&retired);
        }
        self.prune_handlers();
        // A request on a node first attached during layout is now actionable.
        // Honor it before autofocus, without scanning on every clean frame.
        if self.tree.pending_focus_attachment_revision() != focus_attachments_before_layout {
            self.adopted_focus_epoch = None;
            self.adopt_external_focus_change();
        }
        // Layout builders create their retained controls during the first
        // layout. Resolve initial autofocus once those controls exist, without
        // reclaiming focus on later frames or after an explicit input decision.
        if self.initial_focus == InitialFocus::AwaitingLayout {
            self.set_focus_with_external_selection(self.tree.autofocus_element(), false);
        }
        let replaces_detached_focus = focused_at_start
            .is_some_and(|focused| !self.tree.element_exists(focused))
            && (self.focused.is_none()
                || self
                    .focused
                    .and_then(|focused| self.tree.focus_node_at(focused))
                    .and_then(|node| node.scope_owner())
                    .is_some_and(|scope| scope.focused_child().is_none()));
        // A modal that has just taken the focus passes it to its own
        // autofocus, never to a page that mounted in the same frame.
        let opened_modal = self.focused.filter(|&focused| {
            focused_at_start != Some(focused) && self.tree.is_unfocused_modal_scope(focused)
        });
        if let Some(modal) = opened_modal {
            self.tree.keep_mounted_autofocus_in(modal);
        }
        if let Some(next) = self
            .tree
            .finish_mounted_autofocus(replaces_detached_focus || opened_modal.is_some())
        {
            self.set_focus_with_external_selection(Some(next), false);
        }
        if let Some(next) = self.tree.finish_updated_autofocus(self.focused) {
            self.set_focus_with_external_selection(Some(next), false);
        }
        self.settle_scope_autofocus(false);
        if let Some(next) = self
            .tree
            .finish_named_route_focus(focused_at_start, self.focused)
        {
            self.set_focus_with_external_selection(Some(next), false);
        }
        self.settle_view_focus_entry();
        let composite_span = profiling::PhaseSpan::start();
        let (composited, animations_active) = self.tree.update_compositor(now)?;
        let composite = composite_span.elapsed_us();
        // Layout and the compositor's translations are final. Reuse this
        // hit route for the post-paint mouse tracker update.
        // Late autofocus or a newly mounted focus scope can retire the echo
        // after ordinary layout. Never paint the preceding field's revealed
        // glyph on the frame where it loses focus.
        if active_password_echo
            .is_some_and(|old| self.focused != Some(old) && self.tree.element_exists(old))
        {
            self.tree.layout_for_frame(constraints)?;
        }
        let editor_toolbar_hidden =
            self.sync_editable_toolbar_viewport() | editor_toolbar_hidden_before_layout;
        let floating_caret_live = self.sample_floating_caret(now);
        let region = self.active_selectable_handles;
        let editable_handles_live = self.sync_text_selection_handles(now);
        let selectable_handles_live = self.sync_selectable_region_handles(now);
        let selection_handles_live = editable_handles_live || selectable_handles_live;
        if selection_handles_live
            && self.tree.refresh_selection_overlays_for_presentation(
                self.focused.filter(|_| editable_handles_live),
                region.filter(|_| selectable_handles_live),
                constraints,
            )?
        {
            for (action, handler) in self.tree.take_pending_handlers() {
                self.handlers_stale = true;
                self.handlers.insert(action, handler);
            }
        }
        let geometry = self.tree.diagnostics();
        let hit_revision = self.tree.hover_hit_revision();
        let stationary_hover_hits = if geometry.layouts != before.layouts
            || geometry.scroll_offset_updates != before.scroll_offset_updates
            || self.hover_hit_revision != hit_revision
        {
            self.hover_hit_revision = hit_revision;
            Some(self.collect_stationary_hover_hits())
        } else {
            None
        };
        self.cursor_blink_deadline = self.focused.and_then(|editor| {
            self.tree
                .sample_focused_cursor(editor, now, self.debug_deterministic_cursor)
        });
        let semantics_span = profiling::PhaseSpan::start();
        self.sync_semantics_debugger_handle();
        self.sync_semantics_activation();
        self.sync_semantic_clipboard();
        self.sync_platform_view_semantics();
        self.tree.try_update_semantics()?;
        let (semantics, paint_span) = semantics_span.lap();
        let display_list = self.tree.try_paint()?;
        #[cfg(debug_assertions)]
        let display_list = {
            let mut output = display_list;
            if let Some(size) = self.tree.root_layout_size() {
                self.debug_view_paint.paint(&mut output, size);
            }
            output
        };
        let paint = paint_span.elapsed_us();
        // A paint-time delegate can commit geometry after the initial
        // semantics pass. Publish those bounds with this frame, without
        // another layout or an extra pass on ordinary clean frames.
        let semantics = if self.tree.has_pending_semantics_update() {
            let _guard = tracing::info_span!("incular.semantics_after_paint").entered();
            let span = profiling::PhaseSpan::start();
            self.tree.try_update_semantics()?;
            semantics.saturating_add(span.elapsed_us())
        } else {
            semantics
        };
        self.publish_semantics_update();
        // Flutter `RenderView._updateSystemChrome`: the paint flattened the
        // compositor, so its annotations describe this frame.
        self.update_system_ui_overlay_style_from_annotations();
        if let Some(hits) = stationary_hover_hits {
            self.deliver_stationary_hover_hits(hits);
        }
        self.sync_text_input_client();
        self.sync_mounted_system_context_menu();
        self.sync_mounted_text_histories();
        self.sync_undo_manager_state();
        let platform_view_semantics_dirty = self.sync_platform_views();
        // A focused field whose value or selection changed scrolls its
        // ancestors to show the caret; the next frame lays that out.
        let caret_revealed = self.show_focused_caret_on_screen();
        let editor_toolbar_restored = self.restore_editable_toolbar_after_scroll();
        // End-of-frame reset: recomputed from every demand source, not
        // blindly cleared. `fling_live` above is one source — a write
        // before layout alone would not survive this assignment, so it
        // is ORed back in. Nothing else in this frame clears the flag:
        // intermediate paths only ever set it.
        self.frame_requested = fling_live
            || self.selection_edge_scroll.is_some()
            || platform_view_semantics_dirty
            || editor_toolbar_restored
            || editor_toolbar_hidden
            || caret_revealed
            || gesture_timers_live
            || tooltip_timers_live
            || (text_long_press_live && self.text_long_press.is_some())
            || scrollbar_live
            || scrollbar_press_live
            || floating_caret_live
            || selection_handles_live
            || !self.pending.is_empty()
            || self.reactive.borrow().has_work()
            || crate::environment::has_deferred_invalidations()
            || animations_active;
        // The engine submission decision belongs to this completed scene.
        // Deferrals installed by a post-frame callback affect later scenes,
        // not the one whose paint just finished.
        if self.window_id.is_some() {
            self.submit_window_frame = self.first_frame.prepare_submission();
        }
        // Flutter `addPostFrameCallback`: after layout and paint.
        incular_animation::scheduler::end_frame(now);
        let after = self.tree.diagnostics();
        let timings = FrameTimings {
            event_processing: std::mem::take(&mut self.pending_event_processing_us),
            runtime_messages,
            build,
            layout,
            composite,
            semantics,
            paint,
            cpu_total: runtime_messages + build + layout + composite + semantics + paint,
        };
        self.prune_stale_deferred_back();
        tracing::debug!(
            target: "incular::frame",
            cpu_total_us = timings.cpu_total,
            build_us = timings.build,
            layout_us = timings.layout,
            paint_us = timings.paint,
        );
        Ok((
            display_list.clone(),
            FrameStats {
                updated_elements: updated,
                rebuilt_elements: after.rebuilds - before.rebuilds,
                laid_out_render_objects: after.layouts - before.layouts,
                repainted_render_objects: after.paints - before.paints,
                composited: u64::from(composited),
                active_animations: u64::from(animations_active),
                display_list_commands: display_list.len(),
                // A post-frame callback can change a controller even when
                // no animation ticker or ordinary widget build was requested.
                requested_another_frame: self.frame_requested
                    || self.tree.has_dirty_dependencies()
                    || self.tree.has_running_slot_animations(now)
                    || self.tree.has_pending_sliver_updates(),
                timings,
            },
        ))
    }
    #[must_use]
    pub fn diagnostics(&self) -> Diagnostics {
        self.tree.diagnostics()
    }
    /// Queues every registered builder for the next frame's build drain,
    /// application root first so descendants it unmounts are skipped.
    #[cfg(any(debug_assertions, feature = "devtools", feature = "hot-reload"))]
    pub(crate) fn reassemble(&mut self) {
        self.warm_up_packet_lock = true;
        self.tree.retry_failed_preview_layouts();
        // Hot reload shows changed enter animations right away.
        incular_widgets::motion::replay_enter_animations();
        let root = self.application_root;
        let mut reactive = self.reactive.borrow_mut();
        for id in root
            .into_iter()
            .chain(self.builders.keys().copied().filter(|id| Some(*id) != root))
        {
            #[cfg(feature = "devtools")]
            reactive.note_cause(id, InvalidationCause::Manual);
            reactive.enqueue(id);
        }
        drop(reactive);
        self.frame_requested = true;
    }
    /// Rebuilds one registered builder outside the frame drain. Route
    /// outlets use this to refresh mounted content deterministically
    /// before framing, rather than only when reactive dependencies fire.
    pub(crate) fn rebuild_from_builder(&mut self, id: ElementId) -> Result<(), TreeError> {
        #[cfg(not(target_arch = "wasm32"))]
        let _file_image_scope = self.file_image_worker.enter();
        self.reactive.borrow_mut().refresh(id);
        let widget = {
            let _span = self.tree.debug_build_span(id);
            let _build_scope = BuildScopeGuard::enter(self.builder_scope(id));
            self.builders.get_mut(&id).expect("registered builder")()
        };
        let mut widget = widget;
        self.prepare_widget(&mut widget);
        self.tree.update(id, widget)?;
        Ok(())
    }
    fn prepare_widget(&mut self, widget: &mut Widget) {
        self.handlers_stale = true;
        let handlers = &mut self.handlers;
        let tree = &mut self.tree;
        widget.bind_callbacks(&mut |callback| {
            let id = tree.allocate_action();
            handlers.insert(id, callback);
            id
        });
    }
    fn activate_action(&mut self, action: ActionId) -> bool {
        let mut handled = false;
        if let Some(callback) = self.handlers.get(&action).cloned() {
            callback();
            handled = true;
        }
        if let Some(callback) = self.legacy_action_handler.as_mut() {
            callback(action);
            handled = true;
        }
        self.frame_requested |= handled;
        handled
    }

    /// Releases what the runtime holds for the elements that went away.
    /// `awaiting_editor` keeps its undo history until its replacement mounts.
    fn forget_unmounted(&mut self, awaiting_editor: Option<ElementId>) {
        let removed = self.tree.take_unmounted();
        for id in &removed {
            self.handlers_stale = true;
            remove_rare(&mut self.builders, id);
            self.reactive.borrow_mut().forget(*id);
            if let Some(scope) = remove_rare(&mut self.owner_scopes, id) {
                scope.cancel();
            }
            if awaiting_editor != Some(*id) {
                remove_rare(&mut self.text_histories, id);
            }
        }
        self.tree.recycle_unmounted(removed);
    }

    fn prune_handlers(&mut self) {
        if !std::mem::take(&mut self.handlers_stale) || self.handlers.is_empty() {
            return;
        }
        let active = &mut self.live_action_scratch;
        self.tree.collect_action_ids(active);
        self.handlers.retain(|id, _| active.contains(id));
        // Reuse the table for similarly sized rebuilds, without retaining a
        // peak-sized allocation after a large subtree goes away.
        let live = active.len();
        if live == 0 {
            active.shrink_to_fit();
        } else if active.capacity() > live.saturating_mul(8).max(128) {
            active.shrink_to(live.saturating_mul(2));
        }
    }
    fn set_hover(&mut self, next: Option<ElementId>) {
        if self.hovered_button == next {
            return;
        }
        if let Some(previous) = self.hovered_button {
            let _ = self
                .tree
                .set_button_interaction(previous, Some(false), None, None);
            if let Some(action) = self.tree.hover_actions_for_element(previous).1
                && let Some(callback) = self.handlers.get(&action).cloned()
            {
                callback();
            }
        }
        self.hovered_button = next;
        if let Some(current) = next {
            if self.pressed_button != Some(current) {
                let _ = self
                    .tree
                    .set_button_interaction(current, Some(true), None, None);
            }
            if let Some(action) = self.tree.hover_actions_for_element(current).0
                && let Some(callback) = self.handlers.get(&action).cloned()
            {
                callback();
            }
        }
        self.frame_requested = true;
    }
}

/// Framework-controlled build scope for declarative roots. It intentionally
/// exposes no element IDs or scheduler handles. Signals use the runtime's
/// scoped collector while a builder executes; reads outside a build simply
/// do not create dependencies.
fn us_since_instant(started: incular_core::time::Instant) -> u32 {
    started.elapsed().as_micros().try_into().unwrap_or(u32::MAX)
}

/// A platform view the runtime has seen mounted.
pub(crate) struct PlatformViewRecord {
    controller: incular_widgets::PlatformViewController,
    focus_node: Option<incular_widgets::FocusNode>,
    semantic_created: bool,
    /// The last `Place` command sent.
    placed: Option<PlatformViewCommand>,
    /// Whether the view was in the tree at the last frame.
    mounted: bool,
}

impl Runtime {
    fn handle_platform_view_event(&mut self, event: PlatformViewHostEvent) {
        let Some(record) = self.platform_views.get(&event.id()) else {
            return;
        };
        if record.controller.is_disposed() || record.controller.has_creation_failed() {
            return;
        }
        match event {
            PlatformViewHostEvent::CreationFailed(report) => {
                if !record.controller.reject_creation(report.error.clone()) {
                    return;
                }
                let id = report.id;
                let context = record.controller.framework_creation_failure_context();
                self.platform_view_commands
                    .retain(|command| command.id() != id);
                let reported = context.is_none()
                    && incular_core::ApplicationErrorHook::dispatch(
                        &incular_core::FlutterErrorDetails::new(report.error.to_string())
                            .library("runtime")
                            .context(incular_core::ErrorDescription::new(
                                "while creating a platform view",
                            )),
                    );
                if context.is_none()
                    && !reported
                    && self.platform_view_creation_error_observers.is_empty()
                {
                    framework_fallback_error!(?id, error = %report.error, "platform view creation failed");
                }
                for observer in &self.platform_view_creation_error_observers {
                    observer(&report);
                }
                self.request_frame();
                if let Some(context) = context {
                    use incular_core::{ErrorDescription, FlutterError, FlutterErrorDetails};
                    FlutterError::report_error(
                        &FlutterErrorDetails::from_error(&report.error)
                            .library("widgets")
                            .context(ErrorDescription::new(context)),
                    );
                }
            }
            // A layout can collapse or hide the view while the host is
            // still creating it. Retain that acknowledgement for a remount.
            PlatformViewHostEvent::Created(_) => {
                if !record.controller.is_created() {
                    let mounted = record.mounted;
                    record.controller.acknowledge_creation();
                    // The independently owned controller can finish after
                    // its surface is removed. There is then nothing to
                    // paint; a later remount will observe the created state.
                    if mounted {
                        self.request_frame();
                    }
                }
            }
            PlatformViewHostEvent::Focused(_) => {
                if record.mounted
                    && let Some(node) = &record.focus_node
                    && !node.has_primary_focus()
                {
                    node.request_focus();
                    self.request_frame();
                }
            }
            PlatformViewHostEvent::FocusFailed {
                id,
                operation,
                error,
            } => {
                let Some(context) = record
                    .controller
                    .focus_error_context(operation, error.kind())
                else {
                    return;
                };
                let reported = incular_core::ApplicationErrorHook::dispatch(
                    &incular_core::FlutterErrorDetails::new(error.to_string())
                        .library("runtime")
                        .context(incular_core::ErrorDescription::new(
                            "while changing platform view focus",
                        )),
                );
                if !reported && self.platform_view_focus_error_observers.is_empty() {
                    framework_fallback_error!(?id, ?operation, %error, "{context}");
                }
                let report = PlatformViewFocusError {
                    id,
                    operation,
                    context,
                    error,
                };
                for observer in &self.platform_view_focus_error_observers {
                    observer(&report);
                }
            }
        }
    }

    fn sync_platform_view_semantics(&mut self) {
        for (&id, record) in &mut self.platform_views {
            let created = record.controller.is_created();
            if record.semantic_created != created {
                record.semantic_created = created;
                self.tree.mark_platform_view_semantics(id);
            }
        }
    }

    /// Flutter's platform view render objects report their size and offset
    /// to the host after layout (`resize` and `offset`). Collects each
    /// mounted view's commands, then sends a `Place` for every view whose
    /// placement changed, and hides views that left the tree.
    fn sync_platform_views(&mut self) -> bool {
        let placements = self.tree.platform_view_placements();
        for record in self.platform_views.values_mut() {
            record.mounted = false;
        }
        for placement in placements {
            if placement.controller.is_disposed() || placement.controller.has_creation_failed() {
                continue;
            }
            let id = placement.controller.id();
            let place = placement
                .initial_layout
                .filter(|_| {
                    placement.controller.is_created()
                        || placement.controller.may_present_before_creation()
                })
                .map(|_| PlatformViewCommand::Place {
                    id,
                    bounds: placement.bounds,
                    visible_bounds: placement
                        .visible_bounds
                        .unwrap_or(Rect::from_origin_size(placement.bounds.origin, Size::ZERO)),
                    visible: placement.visible_bounds.is_some(),
                });
            let record = self
                .platform_views
                .entry(id)
                .or_insert_with(|| PlatformViewRecord {
                    controller: placement.controller.clone(),
                    focus_node: None,
                    semantic_created: false,
                    placed: None,
                    mounted: true,
                });
            record.mounted = true;
            record.focus_node = placement.focus_node;
            // Creation includes its first local size and window position
            // when it was deferred, and precedes the first Place.
            record
                .controller
                .record_initial_layout(placement.initial_layout);
            self.platform_view_commands
                .extend(record.controller.take_commands());
            let Some(place) = place else {
                continue;
            };
            if record.placed.as_ref() == Some(&place) {
                continue;
            }
            record.placed = Some(place.clone());
            self.platform_view_commands.push_back(place);
        }
        for record in self.platform_views.values_mut() {
            if record.mounted {
                continue;
            }
            record.focus_node = None;
            self.platform_view_commands
                .extend(record.controller.take_commands());
            if let Some(PlatformViewCommand::Place {
                id,
                bounds,
                visible_bounds,
                visible: true,
            }) = record.placed
                && !record.controller.is_disposed()
                && !record.controller.has_creation_failed()
            {
                let hidden = PlatformViewCommand::Place {
                    id,
                    bounds,
                    visible_bounds,
                    visible: false,
                };
                record.placed = Some(hidden.clone());
                self.platform_view_commands.push_back(hidden);
            }
        }
        self.retire_disposed_platform_views()
    }

    /// Moves the commands queued on every known controller since the last
    /// frame, such as forwarded pointers, into the window's queue.
    fn collect_platform_view_commands(&mut self) {
        for record in self.platform_views.values() {
            self.platform_view_commands
                .extend(record.controller.take_commands());
        }
        if self.retire_disposed_platform_views() {
            self.request_frame();
        }
    }

    fn retire_disposed_platform_views(&mut self) -> bool {
        let mut semantics_dirty = false;
        self.platform_views.retain(|&id, record| {
            if !record.controller.is_disposed() {
                return true;
            }
            if record.semantic_created {
                self.tree.mark_platform_view_semantics(id);
                semantics_dirty = true;
            }
            false
        });
        semantics_dirty
    }
}

impl incular_widgets::SequentialFocusHost for Runtime {
    fn traverse_sequential_focus(&mut self, reverse: bool) -> bool {
        self.focus_next(reverse)
    }
}

#[cfg(test)]
#[path = "../tests/unit/action_scratch.rs"]
mod tests;
