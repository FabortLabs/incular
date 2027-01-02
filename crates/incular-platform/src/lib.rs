//! Platform-owned window data and normalized native events.
//!
//! Layout stays in logical pixels. This crate is the single conversion boundary
//! between those coordinates and physical surface/window coordinates.

use directories::ProjectDirs;
use incular_config::{
    ApplicationDefaults, ViewConfiguration, ViewConfigurationError, ViewConstraints,
};
use incular_core::{Color, InputEvent, KeyboardEvent, Offset, Rect, Size};
use std::{fmt, path::PathBuf};

mod application_activation;
mod application_locale;
mod application_shell;
pub mod autofill;
mod back_gesture;
pub mod background;
pub mod badge;
mod browser_context_menu;
#[cfg(target_arch = "wasm32")]
mod browser_tab_handoff;
#[cfg(target_arch = "wasm32")]
#[doc(hidden)]
pub use browser_tab_handoff::DomTabHandoffGate;
mod browser_iframe_drag;
pub use browser_iframe_drag::{BrowserIframeDragGuard, suppress_browser_iframe_pointer_events};
mod android_text_input;
#[cfg(target_arch = "wasm32")]
mod browser_input_action;
mod capabilities;
mod channel_buffer_control;
pub mod clipboard;
mod clipboard_channel;
mod content_sensitivity;
mod data_transfer;
mod deferred_component;
pub mod device;
mod display;
mod file_dialog;
mod frame_rate;
pub use frame_rate::{FrameRate, FrameRatePreference, InvalidFrameRate};
pub mod files;
mod flutter_app_exit;
mod flutter_basic_message_channel;
mod flutter_channel_profile;
mod flutter_event_channel;
mod flutter_floating_cursor;
mod flutter_inbound_messenger;
mod flutter_keyboard_state;
mod flutter_lifecycle;
mod flutter_lifecycle_listener;
mod flutter_mock_messenger;
mod flutter_platform_channel;
mod flutter_restoration;
mod flutter_restoration_session;
mod flutter_scribble;
mod flutter_text_input_config;
mod flutter_text_input_controls;
mod flutter_text_input_style;
mod flutter_text_selection_actions;
mod handwriting;
mod haptic_feedback;
pub mod haptics;
mod keyboard_inserted_content;
pub use android_text_input::{flutter_android_autofill_hint, flutter_android_input_type};
pub use flutter_text_input_config::FlutterTextInputConfiguration;
pub use flutter_text_input_controls::{
    FlutterSelectionRect, FlutterTextInputClientEvent, FlutterTextInputControl,
    FlutterTextInputControlUpdate, FlutterTextInputControls, FlutterTextInputControlsError,
    FlutterTextInputWireCall, FlutterTextInputWireError,
};
pub use flutter_text_input_style::{
    FlutterTextInputAlignment, FlutterTextInputStyle, FlutterTextInputStyleSendError,
    FlutterTextInputWeight, InvalidFlutterTextInputStyleNumber,
};
pub use flutter_text_selection_actions::{TextSelectionAction, TextSelectionActionRequest};
pub use keyboard_inserted_content::{KeyboardInsertedContent, KeyboardInsertedContentError};
mod android_view_motion;
pub mod icon_shortcuts;
pub mod links;
pub mod message_codecs;
pub mod network;
pub mod notifications;
mod operation;
pub mod permissions;
mod platform_view;
mod pointer;
mod process_text;
pub mod screen;
mod scribe;
mod semantics_messages;
mod sensitive_content_service;
pub mod share;
mod spell_check;
pub mod store_review;
mod system_chrome;
mod system_context_menu;
mod system_environment;
mod system_navigator;
mod system_sound;
mod system_ui_overlay_style;
mod undo_manager;
pub mod web_auth;
mod window_control;
mod window_placement;

pub use android_view_motion::{
    AndroidMotionPointer, AndroidPointerCoords, AndroidPointerProperties, AndroidViewMotionEvent,
    AndroidViewMotionEventConverter, AndroidViewPointerSample,
};
pub use application_activation::{
    ApplicationActivation, GlobalShortcutChord, GlobalShortcutChordError, GlobalShortcutError,
    GlobalShortcutId, LaunchActivation, SingleInstancePolicy, SingleInstancePolicyError,
    UrlActivation,
};
pub use application_shell::{
    ApplicationBadge, ApplicationShellError, ApplicationShellFeature, TaskbarDockState,
    TaskbarProgress, TaskbarProgressError, TrayItemId, TrayItemPresentation,
};
pub use back_gesture::{
    BACK_GESTURE_CHANNEL, BackGestureEvent, BackGestureMessageError, PredictiveBackEvent, SwipeEdge,
};
pub use browser_context_menu::{BrowserContextMenu, BrowserSelection};
#[cfg(target_arch = "wasm32")]
pub use browser_context_menu::{DomBrowserSelection, DomContextMenuError, DomContextMenuMessenger};
#[cfg(target_arch = "wasm32")]
#[doc(hidden)]
pub use browser_input_action::update_dom_enter_key_hint;
pub use capabilities::{
    AdvancedInputCapabilities, ApplicationServiceCapabilities, CapabilitySupport,
    DataTransferCapabilities, DisplayPlacementCapabilities, NativeMenuCapabilities,
    PlatformCapabilities, TransientSurfaceCapabilities, WindowControlCapabilities,
};
pub use channel_buffer_control::FlutterChannelControlError;
pub use clipboard_channel::{ClipboardChannelError, FlutterClipboardCodec};
pub use content_sensitivity::{
    ContentSensitivityBackend, ContentSensitivityCapability, ContentSensitivityNoOpReason,
    ContentSensitivityOutcome, HidingContentSensitivityBackend, MemoryContentSensitivityBackend,
    NoopContentSensitivityBackend, WINDOW_SHARING_CHANGED, is_app_hidden_from_own_capture,
    set_app_hidden_from_own_capture,
};
pub use data_transfer::{
    Clipboard, ClipboardCapabilities, ClipboardError, ClipboardTextReadCompletion,
    ClipboardWriteReport, DataTransfer, ExternalDragEvent, ExternalDragPhase, ExternalDragResponse,
    MediaType, MemoryClipboard, TransferData, TransferDataError, TransferFormat,
    TransferFormatCapabilities, TransferImage, TransferItem, TransferOperation, TransferOperations,
    TransferReadRequest, TransferRepresentation,
};
pub use deferred_component::{DeferredComponent, DeferredComponentError};
pub use display::{
    DisplayId, DisplayPlacementArea, DisplaySnapshot, LogicalDisplayPosition,
    LogicalScreenPosition, LogicalScreenRect, PhysicalDisplayPosition, PhysicalScreenPosition,
    PhysicalScreenRect,
};
pub use file_dialog::{
    DocumentActivation, DocumentDescriptor, FileContentType, FileContentTypeKind,
    FileDialogCapabilities, FileDialogError, FileDialogFilter, FileDialogFilterId, FileDialogKind,
    FileDialogOption, FileDialogOptions, FileDialogOutcome, FileDialogRequest, FileDialogRequestId,
    FileDialogSelection, FileDialogValidationError, FileExtension,
};
pub use flutter_app_exit::{
    AppExitObserverFailure, AppExitObservers, AppExitResponse, AppExitSubscription, AppExitType,
    FlutterAppExit,
};
pub use flutter_basic_message_channel::{
    FlutterBasicMessageChannel, FlutterBasicMessageError, FlutterBasicMessageReply,
    FlutterMessageCodec,
};
pub use flutter_channel_profile::{
    PlatformChannelProfile, PlatformChannelProfiler, PlatformChannelStats,
    ProfiledFlutterPlatformMessenger,
};
pub use flutter_event_channel::{
    FlutterEventOperation, FlutterEventSubscription, FlutterEventTask, FlutterJsonBroadcast,
    FlutterJsonEventChannel, FlutterJsonStreamEvent,
};
pub use flutter_floating_cursor::{
    FloatingCursorDragState, FlutterFloatingCursorPoint, FlutterFloatingCursorPointError,
};
pub use flutter_inbound_messenger::{
    FlutterBinaryPayload, FlutterBinaryReply, FlutterChannelMicrotask, FlutterInboundMessenger,
};
pub use flutter_keyboard_state::{FlutterKeyboardState, FlutterKeyboardSyncError};
pub use flutter_lifecycle::{
    AppLifecycleBinding, AppLifecycleCallback, AppLifecycleError, AppLifecycleObservers,
    AppLifecycleState, AppLifecycleStateChange, AppLifecycleSubscription,
};
pub use flutter_lifecycle_listener::{
    AppExitRequestCallback, AppLifecycleListener, AppLifecycleListenerOptions,
};
pub use flutter_mock_messenger::{
    FlutterMockHandler, FlutterMockMessenger, FlutterMockNullTransport,
};
pub use flutter_platform_channel::{
    FlutterJsonMethodChannel, FlutterJsonMethodReply, FlutterJsonMethodResult,
    FlutterPlatformChannelError, FlutterPlatformMessenger,
};
pub use flutter_restoration::{
    FlutterRestorationBucket, FlutterRestorationChannel, FlutterRestorationError,
    FlutterRestorationGet, FlutterRestorationRoot, FlutterRestorationWritableRoot,
};
pub use flutter_restoration_session::{
    FlutterRestorationBucketError, FlutterRestorationBucketHandle, FlutterRestorationDebugOwner,
    FlutterRestorationSession, debug_is_serializable_for_restoration,
};
pub use flutter_scribble::{
    FlutterMountedScribbleTargets, FlutterScribbleClient, FlutterScribbleError,
    FlutterScribbleRegistry,
};
pub use handwriting::{HandwritingEvent, TextInputGeometry};
pub use haptic_feedback::{HapticFeedback, HapticFeedbackError, HapticFeedbackType};
pub use incular_config::{TransparencyMode, WindowSizePolicy};
pub use incular_core::{AppBuildVersion, app_build_version};
pub use operation::{
    NativeOperationCompletion, NativeRequestId, PlatformOperationError, PlatformOperationErrorKind,
    PlatformOperationResult,
};
pub use process_text::{
    DefaultProcessTextService, ProcessTextAction, ProcessTextError, ProcessTextRequest,
    ProcessTextService,
};
pub use scribe::{Scribe, ScribeError};
pub use semantics_messages::{
    AccessibilityMessenger, Assertiveness, CustomSemanticsEvent, SemanticsAnnouncement,
    SemanticsEvent, SemanticsMessageError, SemanticsNodeErrorReport, SemanticsService,
};
mod flutter_android_view_creation;
pub use flutter_android_view_creation::{
    AndroidViewCreateRequest, AndroidViewCreation, AndroidViewCreationError,
    AndroidViewCreationMode, FlutterAndroidViewCreation,
};
mod flutter_android_view_gestures;
pub use application_locale::ApplicationLocale;
pub use flutter_android_view_gestures::{
    AndroidGestureRejectionError, AndroidGestureRejectionProtocol, FlutterAndroidViewGestures,
};
mod flutter_darwin_view_gestures;
pub use flutter_darwin_view_gestures::{DarwinViewGestureError, FlutterDarwinViewGestures};
pub use platform_view::{
    PlatformViewCommand, PlatformViewCompositing, PlatformViewCreationError,
    PlatformViewFocusError, PlatformViewFocusOperation, PlatformViewHostEvent, PlatformViewId,
    PlatformViewPointerEvent, next_platform_view_id,
};
pub use pointer::{
    CursorGrabMode, HoverDeviceChange, HoverDeviceEvent, LogicalWindowPosition,
    LogicalWindowPositionError, NativePointerSample, PointerMetadata, RelativeMouseMotionEvent,
};
pub use sensitive_content_service::{SensitiveContentService, SensitiveContentServiceError};
pub use spell_check::{
    DefaultSpellCheckService, FLUTTER_SPELL_CHECK_CHANNEL, FlutterSpellCheckReply,
    SpellCheckCallback, SpellCheckResultCallback, SpellCheckResults, SpellCheckService,
    SpellCheckSuggestionsCallback, SpellCheckWordAction, SpellCheckWordCallback, SuggestionSpan,
};
pub use system_chrome::{
    ApplicationSwitcherDescription, DeviceOrientation, SystemChrome, SystemUiChangeCallback,
    SystemUiChangeMessageError, SystemUiMode, SystemUiOverlay, SystemUiOverlayStyleError,
    SystemUiOverlayStyleErrorCallback, SystemUiOverlayTask,
};
pub use system_context_menu::{
    CheckedSystemContextMenuError, SystemContextMenuCommand, SystemContextMenuController,
    SystemContextMenuEntry, SystemContextMenuError, SystemContextMenuItem,
    SystemContextMenuItemRequest, SystemContextMenuRequest, SystemContextMenus,
};
pub use system_environment::{
    MemorySystemEnvironmentProvider, SystemEnvironmentPreferences, SystemEnvironmentProvider,
    canonicalize_system_locales, system_text_scale,
};
pub use system_navigator::{RouteInformationUpdate, SystemNavigator};
pub use system_sound::{SystemSound, SystemSoundType};
pub use system_ui_overlay_style::SystemUiOverlayStyle;
pub use undo_manager::{
    UndoDirection, UndoManager, UndoManagerClient, UndoManagerCommand, UndoManagerErrorReport,
    UndoManagerInvocationError, UndoManagerMessenger, UndoManagerSendError,
};
pub use window_control::{
    LogicalSizeLimits, LogicalSizeLimitsError, UserAttentionType, WindowIcon, WindowIconError,
    WindowKind, WindowLevel, WindowObservedState, WindowRequestedState,
};
pub use window_placement::{
    WindowPlacement, WindowPositioner, WindowPositionerAnchor, WindowPositionerConstraintAdjustment,
};

/// Resolves the persistent, local application-data directory through the
/// operating system's standard project-directory conventions.
///
/// The caller supplies a stable application identifier (normally a reverse
/// domain ID).  Incular intentionally never derives it from a window title,
/// executable path, current directory, or transient window ID.  Restoration
/// snapshots belong in local data rather than the regenerable cache directory.
///
/// After an embedder calls [`set_application_data_root`], the directory is
/// `<root>/<application_id>` instead.
#[must_use]
pub fn application_data_local_directory(application_id: &str) -> Option<PathBuf> {
    if application_id.trim().is_empty() {
        return None;
    }
    if let Some(root) = APPLICATION_DATA_ROOT.get() {
        return Some(root.join(application_id));
    }
    ProjectDirs::from("org", "Incular", application_id)
        .map(|directories| directories.data_local_dir().to_path_buf())
}

static APPLICATION_DATA_ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The directory for what the application can make again. The system may empty
/// it. `application_id` is as for [`application_data_local_directory`].
#[must_use]
pub fn application_cache_directory(application_id: &str) -> Option<PathBuf> {
    if application_id.trim().is_empty() {
        return None;
    }
    if let Some(root) = APPLICATION_CACHE_ROOT.get() {
        return Some(root.join(application_id));
    }
    ProjectDirs::from("org", "Incular", application_id)
        .map(|directories| directories.cache_dir().to_path_buf())
}

static APPLICATION_CACHE_ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Like [`set_application_data_root`], for [`application_cache_directory`].
pub fn set_application_cache_root(root: PathBuf) -> bool {
    APPLICATION_CACHE_ROOT.set(root).is_ok()
}

/// Sets the private directory that holds every application's local data,
/// for embedders whose platform has no project-directory convention (Android
/// passes `Context.getFilesDir()`). Call it before the application starts.
///
/// The first root wins for the life of the process; later calls return
/// `false` and change nothing.
pub fn set_application_data_root(root: PathBuf) -> bool {
    APPLICATION_DATA_ROOT.set(root).is_ok()
}

/// Stable identity for an Incular window.
///
/// A [`WindowId`] is deliberately unrelated to a native window handle. Window
/// registries allocate a local slot and a process-wide generation. Closing and
/// then reusing a slot assigns a new generation, so a stale command or an ID
/// belonging to another live application cannot affect this window.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId {
    index: u32,
    generation: u32,
}

impl WindowId {
    /// Creates an ID from a registry slot and its current generation.
    ///
    /// This is public for platform/runtime registries, not for representing a
    /// native ID. Application code normally obtains IDs from `WindowHandle`.
    #[must_use]
    pub const fn from_parts(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }

    /// Returns the stable slot index selected by the owning window registry.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.index
    }

    /// Returns the slot generation used to reject stale handles and commands.
    #[must_use]
    pub const fn generation(self) -> u32 {
        self.generation
    }
}

impl fmt::Debug for WindowId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "WindowId({}, {})", self.index, self.generation)
    }
}

impl fmt::Display for WindowId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Window#{}@{}", self.index + 1, self.generation)
    }
}

/// The portable subset of fullscreen behaviour supported by Incular.
///
/// Borderless fullscreen intentionally avoids exposing platform monitor/video
/// mode handles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fullscreen {
    /// Fills the display the window is on.
    Borderless,
    /// Fills this display. A display that is gone falls back to the one the
    /// window is on.
    BorderlessOn(DisplayId),
}

/// Configuration used when creating an Incular desktop window.
///
/// All sizes are logical pixels. A transparent window is a strict presentation
/// request: a backend must either configure compatible compositor alpha or
/// report that the request is unsupported rather than silently presenting an
/// opaque/black surface.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowOptions {
    pub title: String,
    /// Preferred cadence of scheduled animation frames.
    pub frame_rate: FrameRatePreference,
    pub initial_logical_size: Size,
    /// Selects whether native viewport metrics or retained content own size.
    ///
    /// In [`WindowSizePolicy::Content`] mode `initial_logical_size` is also the
    /// minimum content viewport. The framework follows the retained root's
    /// layout size and can shrink back when primary content becomes smaller.
    /// Paint-only overflow such as shadows and transient overlays does not
    /// resize the native host. This is deliberately independent of window
    /// decorations.
    pub size_policy: WindowSizePolicy,
    pub minimum_logical_size: Option<Size>,
    pub maximum_logical_size: Option<Size>,
    pub resizable: bool,
    pub visible: bool,
    pub decorations: bool,
    pub transparency_mode: TransparencyMode,
    /// Base scene color. This does not change native compositor transparency.
    pub background_color: Color,
    pub maximized: bool,
    pub fullscreen: Option<Fullscreen>,
    pub window_level: WindowLevel,
    pub window_icon: Option<WindowIcon>,
    /// What the window is for. The host styles and focuses each kind
    /// natively; a [`WindowKind::Tooltip`] never activates.
    pub kind: WindowKind,
    /// The window this one belongs to. It stays above its parent and closes
    /// with it.
    pub parent: Option<WindowId>,
    /// Where the window goes relative to its parent. Tooltips, popups and
    /// satellites need one.
    pub placement: Option<WindowPlacement>,
}

impl Default for WindowOptions {
    fn default() -> Self {
        let defaults = ApplicationDefaults::DEFAULT;
        Self {
            title: defaults.window_title.to_owned(),
            frame_rate: FrameRatePreference::Automatic,
            initial_logical_size: defaults.initial_window_size,
            size_policy: defaults.window_size_policy,
            minimum_logical_size: None,
            maximum_logical_size: None,
            resizable: defaults.resizable,
            visible: defaults.visible,
            decorations: defaults.decorations,
            transparency_mode: defaults.transparency_mode,
            background_color: defaults.background_color,
            maximized: defaults.maximized,
            fullscreen: None,
            window_level: WindowLevel::Normal,
            window_icon: None,
            kind: WindowKind::Regular,
            parent: None,
            placement: None,
        }
    }
}

impl WindowOptions {
    /// Creates options with the documented desktop defaults and a chosen title.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }

    /// A dialog. Give it a parent to make it modal.
    #[must_use]
    pub fn dialog(title: impl Into<String>) -> Self {
        Self::new(title).with_kind(WindowKind::Dialog)
    }

    /// A tooltip window the size of its content.
    #[must_use]
    pub fn tooltip(parent: WindowId, anchor: Rect, positioner: WindowPositioner) -> Self {
        Self::transient(WindowKind::Tooltip, parent, anchor, positioner)
    }

    /// A popup window, such as a menu, the size of its content.
    #[must_use]
    pub fn popup(parent: WindowId, anchor: Rect, positioner: WindowPositioner) -> Self {
        Self::transient(WindowKind::Popup, parent, anchor, positioner)
    }

    fn transient(
        kind: WindowKind,
        parent: WindowId,
        anchor: Rect,
        positioner: WindowPositioner,
    ) -> Self {
        Self {
            size_policy: WindowSizePolicy::ShrinkWrap,
            resizable: false,
            decorations: false,
            ..Self::new("")
        }
        .with_kind(kind)
        .with_parent(parent)
        .with_placement(WindowPlacement::at(anchor, positioner))
    }

    /// A tool window placed against its parent's whole frame. Use
    /// [`Self::with_placement`] to attach it to part of the parent instead.
    #[must_use]
    pub fn satellite(
        title: impl Into<String>,
        parent: WindowId,
        positioner: WindowPositioner,
    ) -> Self {
        Self::new(title)
            .with_kind(WindowKind::Satellite)
            .with_parent(parent)
            .with_placement(WindowPlacement::beside_parent(positioner))
    }

    /// Sets the window this one belongs to.
    #[must_use]
    pub const fn with_parent(mut self, parent: WindowId) -> Self {
        self.parent = Some(parent);
        self
    }

    /// Sets where the window goes relative to its parent.
    #[must_use]
    pub const fn with_placement(mut self, placement: WindowPlacement) -> Self {
        self.placement = Some(placement);
        self
    }

    /// Makes the window take the size of its content, as Flutter's
    /// `shrinkWrap` controllers do. See [`WindowSizePolicy::ShrinkWrap`].
    #[must_use]
    pub const fn shrink_wrap(mut self) -> Self {
        self.size_policy = WindowSizePolicy::ShrinkWrap;
        self
    }

    /// Sets what the window is for.
    #[must_use]
    pub fn with_kind(mut self, kind: WindowKind) -> Self {
        self.kind = kind;
        self
    }

    /// Checks size constraints before a native adapter attempts window creation.
    pub fn validate(&self) -> Result<(), WindowOptionsError> {
        if !is_positive_size(self.initial_logical_size) {
            return Err(WindowOptionsError::InvalidInitialSize);
        }
        if self
            .minimum_logical_size
            .is_some_and(|size| !is_positive_size(size))
        {
            return Err(WindowOptionsError::InvalidMinimumSize);
        }
        if self
            .maximum_logical_size
            .is_some_and(|size| !is_positive_size(size))
        {
            return Err(WindowOptionsError::InvalidMaximumSize);
        }
        if let (Some(minimum), Some(maximum)) =
            (self.minimum_logical_size, self.maximum_logical_size)
            && (minimum.width > maximum.width || minimum.height > maximum.height)
        {
            return Err(WindowOptionsError::MinimumExceedsMaximum);
        }
        self.validate_relationship()?;
        // A window that takes its content's size only starts at the initial
        // one, so that need not fit the limits.
        if self.size_policy == WindowSizePolicy::ShrinkWrap {
            return Ok(());
        }
        if self
            .minimum_logical_size
            .is_some_and(|minimum| !size_is_at_least(self.initial_logical_size, minimum))
        {
            return Err(WindowOptionsError::InitialSizeBelowMinimum);
        }
        if self
            .maximum_logical_size
            .is_some_and(|maximum| !size_is_at_least(maximum, self.initial_logical_size))
        {
            return Err(WindowOptionsError::InitialSizeAboveMaximum);
        }
        Ok(())
    }

    fn validate_relationship(&self) -> Result<(), WindowOptionsError> {
        if self.kind == WindowKind::Regular && self.parent.is_some() {
            return Err(WindowOptionsError::UnexpectedParent);
        }
        if self.kind.needs_parent() {
            if self.parent.is_none() {
                return Err(WindowOptionsError::MissingParent(self.kind));
            }
            if self.placement.is_none() {
                return Err(WindowOptionsError::MissingPlacement(self.kind));
            }
        }
        if self
            .placement
            .is_some_and(|placement| !placement.is_valid())
        {
            return Err(WindowOptionsError::InvalidPlacement);
        }
        Ok(())
    }

    pub fn requested_state(&self) -> Result<WindowRequestedState, LogicalSizeLimitsError> {
        let size_limits =
            LogicalSizeLimits::new(self.minimum_logical_size, self.maximum_logical_size)?;
        Ok(WindowRequestedState {
            visible: self.visible,
            minimized: false,
            maximized: self.maximized,
            fullscreen: self.fullscreen,
            resizable: self.resizable,
            decorations: self.decorations,
            size_limits,
            level: self.window_level,
        })
    }
}

fn is_positive_size(size: Size) -> bool {
    size.width.is_finite() && size.height.is_finite() && size.width > 0.0 && size.height > 0.0
}

fn size_is_at_least(left: Size, right: Size) -> bool {
    left.width >= right.width && left.height >= right.height
}

/// A contradiction in portable window-creation constraints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WindowOptionsError {
    #[error("initial logical size must be finite and positive")]
    InvalidInitialSize,
    #[error("minimum logical size must be finite and positive")]
    InvalidMinimumSize,
    #[error("maximum logical size must be finite and positive")]
    InvalidMaximumSize,
    #[error("minimum logical size cannot exceed maximum logical size")]
    MinimumExceedsMaximum,
    #[error("initial logical size cannot be smaller than the minimum logical size")]
    InitialSizeBelowMinimum,
    #[error("initial logical size cannot be larger than the maximum logical size")]
    InitialSizeAboveMaximum,
    #[error("a {0:?} window needs a parent window")]
    MissingParent(WindowKind),
    #[error("a {0:?} window needs a placement relative to its parent")]
    MissingPlacement(WindowKind),
    #[error("a regular window cannot have a parent window")]
    UnexpectedParent,
    #[error("a window placement must be finite and its anchor non-negative in size")]
    InvalidPlacement,
}

/// A UI-thread operation requested for one Incular window.
///
/// Commands are data only: Tokio workers can enqueue them through the runtime
/// UI dispatcher, while native adapters apply them from their event-loop turn.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowCommand {
    pub window_id: WindowId,
    pub operation: WindowOperation,
    pub request_id: Option<NativeRequestId>,
}

impl WindowCommand {
    #[must_use]
    pub const fn new(window_id: WindowId, operation: WindowOperation) -> Self {
        Self {
            window_id,
            operation,
            request_id: None,
        }
    }

    /// Associates this command with one result-bearing runtime request.
    #[must_use]
    pub const fn with_request(
        window_id: WindowId,
        request_id: NativeRequestId,
        operation: WindowOperation,
    ) -> Self {
        Self {
            window_id,
            operation,
            request_id: Some(request_id),
        }
    }
}

/// Operations available through an Incular `WindowHandle`.
///
/// `Close` is an accepted application close operation. A native close gesture
/// is reported first as [`PlatformEvent::CloseRequested`] in a [`WindowEvent`]
/// so applications can accept or cancel it.
#[derive(Clone, Debug, PartialEq)]
pub enum WindowOperation {
    SetTitle(String),
    SetVisible(bool),
    SetLogicalSize(Size),
    SetOuterPosition(PhysicalScreenPosition),
    BeginMoveDrag,
    BeginResizeDrag(incular_core::WindowResizeDirection),
    SetMinimized(bool),
    SetMaximized(bool),
    SetFullscreen(Option<Fullscreen>),
    SetResizable(bool),
    SetDecorations(bool),
    SetLogicalSizeLimits(LogicalSizeLimits),
    SetWindowLevel(WindowLevel),
    SetWindowIcon(Option<WindowIcon>),
    RequestUserAttention(Option<UserAttentionType>),
    SetCursorGrab(CursorGrabMode),
    SetCursorVisible(bool),
    SetCursorPosition(LogicalWindowPosition),
    /// Applies the retained tree's effective capture-protection policy.
    SetContentSensitivity(incular_config::ContentSensitivity),
    /// Changes the animation frame-rate preference for this window.
    SetFrameRate(FrameRatePreference),
    /// Moves the window to another parent without moving it on screen.
    SetParent(WindowId),
    /// Places the window against its parent again.
    SetPlacement(WindowPlacement),
    /// Whether the window takes input. The runtime issues this for the
    /// windows a modal dialog blocks; applications do not send it.
    SetEnabled(bool),
    /// The rotations a phone may show the app in; none leaves it to the
    /// system.
    SetPreferredOrientations(Vec<DeviceOrientation>),
    /// How a phone's status and navigation bars share the screen with the
    /// app. [`SystemUiMode::Manual`] keeps the bars last chosen with
    /// [`Self::SetSystemUiOverlays`].
    SetSystemUiMode(SystemUiMode),
    /// Shows exactly these system bars.
    SetSystemUiOverlays(Vec<SystemUiOverlay>),
    /// Applies the chosen bars again after the system changed them.
    RestoreSystemUiOverlays,
    /// The label and colour of the app in the recent apps list.
    SetSwitcherDescription(ApplicationSwitcherDescription),
    RequestFocus,
    RequestRedraw,
    Close,
}

/// Native lifecycle state for one window, independent of application lifecycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowLifecycle {
    Creating,
    Visible,
    Hidden,
    Focused,
    Unfocused,
    Closing,
    Closed,
}

/// The direction in which a platform transferred focus into a window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowFocusDirection {
    /// Native focus changed without a platform navigation direction.
    #[default]
    Undefined,
    Forward,
    Backward,
}

/// A platform focus notification whose identity survives native handle reuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowFocusEvent {
    pub window_id: WindowId,
    pub focused: bool,
    pub direction: WindowFocusDirection,
}

/// A native event routed to one normalized Incular window.
///
/// Existing [`PlatformEvent`] values remain unchanged and are carried by the
/// `Platform` variant. This lets a single-window runtime keep using
/// `PlatformEvent` while a multi-window runtime associates every input,
/// metrics update, and close request with a [`WindowId`].
#[derive(Clone, Debug, PartialEq)]
pub struct WindowEvent {
    pub window_id: WindowId,
    pub kind: WindowEventKind,
}

impl WindowEvent {
    #[must_use]
    pub const fn new(window_id: WindowId, kind: WindowEventKind) -> Self {
        Self { window_id, kind }
    }

    #[must_use]
    pub fn platform(window_id: WindowId, event: PlatformEvent) -> Self {
        Self::new(window_id, WindowEventKind::Platform(event))
    }

    #[must_use]
    pub const fn lifecycle(window_id: WindowId, lifecycle: WindowLifecycle) -> Self {
        Self::new(window_id, WindowEventKind::Lifecycle(lifecycle))
    }

    /// Creates a routed focus event while keeping its directional metadata.
    #[must_use]
    pub const fn focus(event: WindowFocusEvent) -> Self {
        Self::new(
            event.window_id,
            WindowEventKind::FocusChanged {
                focused: event.focused,
                direction: event.direction,
            },
        )
    }

    #[must_use]
    pub const fn redraw_requested(window_id: WindowId) -> Self {
        Self::new(window_id, WindowEventKind::RedrawRequested)
    }

    #[must_use]
    pub const fn state_changed(window_id: WindowId, state: WindowObservedState) -> Self {
        Self::new(window_id, WindowEventKind::StateChanged(state))
    }

    /// Returns the wrapped legacy event when this is a platform event.
    #[must_use]
    pub fn platform_event(&self) -> Option<&PlatformEvent> {
        match &self.kind {
            WindowEventKind::Platform(event) => Some(event),
            WindowEventKind::Lifecycle(_)
            | WindowEventKind::FocusChanged { .. }
            | WindowEventKind::RedrawRequested
            | WindowEventKind::StateChanged(_) => None,
        }
    }
}

/// Window event data that is not part of the legacy [`PlatformEvent`] stream.
#[derive(Clone, Debug, PartialEq)]
pub enum WindowEventKind {
    /// Existing input, metrics, application lifecycle, or close-request data.
    Platform(PlatformEvent),
    /// A state transition of the native window itself.
    Lifecycle(WindowLifecycle),
    /// A focus change from an embedder that can also supply the direction.
    FocusChanged {
        focused: bool,
        direction: WindowFocusDirection,
    },
    /// The native surface is ready for the target window to present a frame.
    RedrawRequested,
    /// Snapshot of native state that the active backend can actually observe.
    StateChanged(WindowObservedState),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PhysicalSize {
    pub width: u32,
    pub height: u32,
}
impl PhysicalSize {
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.width == 0 || self.height == 0
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowMetrics {
    pub physical_size: PhysicalSize,
    pub scale_factor: f64,
}
impl WindowMetrics {
    #[must_use]
    pub fn new(physical_size: PhysicalSize, scale_factor: f64) -> Self {
        assert!(
            scale_factor.is_finite() && scale_factor > 0.0,
            "scale factor must be positive"
        );
        Self {
            physical_size,
            scale_factor,
        }
    }
    /// Builds the view layout and presentation constraints from the host's
    /// metrics. Native surfaces keep their original integer physical size.
    /// # Errors
    /// Returns an error for an invalid scale or unrepresentable logical bounds.
    pub fn view_configuration(self) -> Result<ViewConfiguration, ViewConfigurationError> {
        ViewConfiguration::from_view_constraints(
            ViewConstraints::tight(Size::new(
                self.physical_size.width as f32,
                self.physical_size.height as f32,
            )),
            self.scale_factor,
        )
    }

    #[must_use]
    pub fn logical_size(self) -> Size {
        Size::new(
            (f64::from(self.physical_size.width) / self.scale_factor) as f32,
            (f64::from(self.physical_size.height) / self.scale_factor) as f32,
        )
    }
    #[must_use]
    pub fn logical_to_physical(self, offset: Offset) -> Offset {
        Offset::new(
            (f64::from(offset.x) * self.scale_factor) as f32,
            (f64::from(offset.y) * self.scale_factor) as f32,
        )
    }
    #[must_use]
    pub fn physical_to_logical(self, offset: Offset) -> Offset {
        self.physical_coordinates_to_logical(f64::from(offset.x), f64::from(offset.y))
    }

    /// Converts a host position or delta without rounding the physical
    /// coordinates or device scale before returning a logical offset.
    #[must_use]
    pub fn physical_coordinates_to_logical(self, x: f64, y: f64) -> Offset {
        Offset::new(
            (x / self.scale_factor) as f32,
            (y / self.scale_factor) as f32,
        )
    }
}

/// Identity of one text-input attachment to a window, independent of native
/// handles. Refocusing an editor after detach produces a fresh identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextInputClientId(pub u64);

impl TextInputClientId {
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Hints supplied to a native IME or soft-keyboard adapter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextInputType {
    #[default]
    Text,
    Multiline,
    /// A numeric keyboard. `signed` allows a leading minus sign and `decimal`
    /// allows a decimal point (Flutter's `TextInputType.numberWithOptions`).
    Number {
        signed: bool,
        decimal: bool,
    },
    /// Numeric credential entry; the platform must not suggest words.
    NumberPassword {
        signed: bool,
        decimal: bool,
    },
    Phone,
    Email,
    Url,
    Password,
    Name,
    StreetAddress,
    DateTime,
    /// Use a custom keyboard without showing the system soft keyboard.
    None,
    WebSearch,
    Twitter,
}

impl TextInputType {
    /// Flutter's wire name for this keyboard policy.
    #[must_use]
    pub const fn flutter_name(self) -> &'static str {
        match self {
            Self::Text => "TextInputType.text",
            Self::Multiline => "TextInputType.multiline",
            Self::Number { .. } | Self::NumberPassword { .. } => "TextInputType.number",
            Self::Phone => "TextInputType.phone",
            Self::Email => "TextInputType.emailAddress",
            Self::Url => "TextInputType.url",
            Self::Password => "TextInputType.visiblePassword",
            Self::Name => "TextInputType.name",
            Self::StreetAddress => "TextInputType.address",
            Self::DateTime => "TextInputType.datetime",
            Self::None => "TextInputType.none",
            Self::WebSearch => "TextInputType.webSearch",
            Self::Twitter => "TextInputType.twitter",
        }
    }

    /// Whether the system soft keyboard may open for this input type.
    #[must_use]
    pub const fn uses_system_keyboard(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Browser inputmode for Flutter-compatible keyboard policies.
    #[must_use]
    pub const fn flutter_html_input_mode(self) -> &'static str {
        match self {
            Self::Number { decimal: true, .. } | Self::NumberPassword { decimal: true, .. } => {
                "decimal"
            }
            Self::Number { decimal: false, .. } | Self::NumberPassword { decimal: false, .. } => {
                "numeric"
            }
            Self::Phone => "tel",
            Self::Email => "email",
            Self::Url => "url",
            Self::None => "none",
            _ => "text",
        }
    }

    /// Flutter's versioned public index for this input type.
    #[must_use]
    pub const fn flutter_index(self) -> u8 {
        match self {
            Self::Text => 0,
            Self::Multiline => 1,
            Self::Number { .. } | Self::NumberPassword { .. } => 2,
            Self::Phone => 3,
            Self::DateTime => 4,
            Self::Email => 5,
            Self::Url => 6,
            Self::Password => 7,
            Self::Name => 8,
            Self::StreetAddress => 9,
            Self::None => 10,
            Self::WebSearch => 11,
            Self::Twitter => 12,
        }
    }

    pub(crate) const fn flutter_number_options(self) -> (Option<bool>, Option<bool>, Option<bool>) {
        match self {
            Self::Number { signed, decimal } => (Some(signed), Some(decimal), Some(false)),
            Self::NumberPassword { signed, decimal } => (Some(signed), Some(decimal), Some(true)),
            _ => (None, None, None),
        }
    }

    #[must_use]
    pub const fn is_password_keyboard(self) -> bool {
        matches!(self, Self::Password | Self::NumberPassword { .. })
    }

    /// Flutter's numeric keyboard with `password: true`.
    #[must_use]
    pub const fn number_password(signed: bool, decimal: bool) -> Self {
        Self::NumberPassword { signed, decimal }
    }

    /// Flutter's `TextInputType.number`: integers only, no sign.
    pub const NUMBER: Self = Self::Number {
        signed: false,
        decimal: false,
    };

    /// Flutter's `TextInputType.numberWithOptions`.
    #[must_use]
    pub const fn number_with_options(signed: bool, decimal: bool) -> Self {
        Self::Number { signed, decimal }
    }
}

impl std::fmt::Display for TextInputType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (signed, decimal, password) = self.flutter_number_options();
        let label = |property| match property {
            Some(true) => "true",
            Some(false) => "false",
            None => "null",
        };
        write!(
            f,
            "TextInputType(name: {}, signed: {}, decimal: {}, password: {})",
            self.flutter_name(),
            label(signed),
            label(decimal),
            label(password),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextInputAction {
    #[default]
    Unspecified,
    None,
    Done,
    Go,
    Search,
    Send,
    Next,
    Previous,
    Newline,
    ContinueAction,
    Join,
    Route,
    EmergencyCall,
}

impl TextInputAction {
    /// Projects Flutter's input action to Android's EditorInfo flags.
    /// iOS-only keys deliberately request the Android default action.
    #[doc(hidden)]
    #[must_use]
    pub const fn android_ime_action(self) -> i32 {
        match self {
            Self::Unspecified
            | Self::ContinueAction
            | Self::Join
            | Self::Route
            | Self::EmergencyCall => 0,
            Self::None | Self::Newline => 1,
            Self::Go => 2,
            Self::Search => 3,
            Self::Send => 4,
            Self::Next => 5,
            Self::Done => 6,
            Self::Previous => 7,
        }
    }

    /// Projects Flutter's input action to the web engine's HTML hint.
    /// An unsupported action leaves the browser to choose its default.
    #[doc(hidden)]
    #[must_use]
    pub const fn web_enter_key_hint(self) -> Option<&'static str> {
        match self {
            Self::Newline => Some("enter"),
            Self::Done => Some("done"),
            Self::Go => Some("go"),
            Self::Search => Some("search"),
            Self::Send => Some("send"),
            Self::Next | Self::ContinueAction => Some("next"),
            Self::Previous => Some("previous"),
            Self::Unspecified | Self::None | Self::Join | Self::Route | Self::EmergencyCall => None,
        }
    }
}

/// Flutter's `TextCapitalization`: the casing a soft keyboard applies
/// automatically.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextCapitalization {
    /// Every word starts with a capital letter.
    Words,
    /// Every sentence starts with a capital letter.
    Sentences,
    /// Every character is capitalized.
    Characters,
    /// The keyboard does not change the case.
    #[default]
    None,
}

/// Flutter's keyboard substitution policy for straight dashes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SmartDashesType {
    Disabled,
    #[default]
    Enabled,
}

/// Flutter's keyboard substitution policy for straight quotes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SmartQuotesType {
    Disabled,
    #[default]
    Enabled,
}

impl SmartDashesType {
    /// Flutter's wire index is a decimal string.
    #[must_use]
    pub const fn flutter_index(self) -> &'static str {
        match self {
            Self::Disabled => "0",
            Self::Enabled => "1",
        }
    }
}

impl SmartQuotesType {
    /// Flutter's wire index is a decimal string.
    #[must_use]
    pub const fn flutter_index(self) -> &'static str {
        match self {
            Self::Disabled => "0",
            Self::Enabled => "1",
        }
    }
}

/// The keyboard hints of Flutter's `TextInputConfiguration` beyond the
/// input type and action. The defaults are Flutter's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextInputTraits {
    /// Whether the platform corrects spelling as the user types.
    pub autocorrect: bool,
    pub smart_dashes_type: SmartDashesType,
    pub smart_quotes_type: SmartQuotesType,
    /// When absent, the embedder supplies its own inline prediction behavior.
    pub enable_inline_prediction: Option<bool>,
    /// Whether the keyboard shows suggestions.
    pub enable_suggestions: bool,
    /// Whether the user may move the selection and use the clipboard.
    pub enable_interactive_selection: bool,
    pub text_capitalization: TextCapitalization,
    /// The keyboard colour scheme; iOS only.
    pub keyboard_appearance: incular_config::Brightness,
    /// Flutter `AutofillHints` names. `None` disables autofill for the
    /// field (`AutofillConfiguration.disabled`); an empty list enables it
    /// without hints.
    pub autofill_hints: Option<Vec<String>>,
    /// Preferred keyboard languages. An explicit empty list clears hints;
    /// `None` leaves the native keyboard's language unspecified.
    pub hint_locales: Option<Vec<incular_config::Locale>>,
    /// Whether the IME may learn from what the user types (Android's
    /// `IME_FLAG_NO_PERSONALIZED_LEARNING` when false).
    pub enable_ime_personalized_learning: bool,
    /// Rich content accepted by this active editor. None advertises no types.
    pub content_mime_types: Option<std::sync::Arc<[String]>>,
}

impl Default for TextInputTraits {
    fn default() -> Self {
        Self {
            autocorrect: true,
            smart_dashes_type: SmartDashesType::Enabled,
            smart_quotes_type: SmartQuotesType::Enabled,
            enable_inline_prediction: None,
            enable_suggestions: true,
            enable_interactive_selection: true,
            text_capitalization: TextCapitalization::None,
            keyboard_appearance: incular_config::Brightness::Light,
            autofill_hints: None,
            hint_locales: None,
            enable_ime_personalized_learning: true,
            content_mime_types: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextInputConfiguration {
    pub client: TextInputClientId,
    pub input_type: TextInputType,
    pub action: TextInputAction,
    pub multiline: bool,
    pub enabled: bool,
    pub read_only: bool,
    pub obscure_text: bool,
    pub traits: TextInputTraits,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextInputState {
    /// Shared, so queuing the state for the platform never copies a long
    /// document.
    pub text: std::sync::Arc<str>,
    pub selection_start: usize,
    pub selection_end: usize,
    pub composing: Option<(usize, usize)>,
}

/// Commands emitted by the runtime and consumed by a native text-input
/// adapter. They contain no window handles and can be queued safely at the
/// runtime boundary.
#[derive(Clone, Debug, PartialEq)]
pub enum TextInputCommand {
    /// Attaches the client, or reconfigures it, without showing the keyboard
    /// (Flutter's `TextInput.setClient`). A keyboard is shown only by a
    /// following [`Self::Show`].
    SetClient {
        configuration: TextInputConfiguration,
        state: TextInputState,
        caret_rect: Rect,
    },
    Update {
        client: TextInputClientId,
        state: TextInputState,
    },
    SetCaretRect {
        client: TextInputClientId,
        rect: Rect,
    },
    /// Shows the soft keyboard for the current client (Flutter's
    /// `TextInput.show`). Sent when a client gains focus, and when the user
    /// taps the focused field after dismissing the keyboard. [`Self::SetClient`]
    /// alone never shows the keyboard.
    Show {
        client: TextInputClientId,
    },
    /// Finishes the outermost retained autofill scope. Hosts without an
    /// explicit password-manager session may leave this command unhandled.
    FinishAutofillContext {
        action: autofill::AutofillContextAction,
    },
    Hide {
        client: TextInputClientId,
    },
    Clear {
        client: TextInputClientId,
    },
}

/// Minimal adapter seam for embedders that own their own text-input bridge.
pub trait TextInputAdapter {
    fn apply(&mut self, command: &TextInputCommand);
}

/// In-memory adapter useful for tests and headless hosts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoryTextInputAdapter {
    commands: Vec<TextInputCommand>,
}

impl MemoryTextInputAdapter {
    #[must_use]
    pub fn commands(&self) -> &[TextInputCommand] {
        &self.commands
    }

    pub fn clear(&mut self) {
        self.commands.clear();
    }
}

impl TextInputAdapter for MemoryTextInputAdapter {
    fn apply(&mut self, command: &TextInputCommand) {
        self.commands.push(command.clone());
    }
}

/// Whether a key press came from a physical keyboard or an input method
/// emitting a key event. Both go through normal key routing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyboardInputSource {
    #[default]
    Physical,
    Virtual,
}

impl KeyboardInputSource {
    /// Classifies Android's KeyEvent flags and KeyCharacterMap device ID.
    #[must_use]
    pub const fn from_android(flags: i32, device_id: i32) -> Self {
        const FLAG_SOFT_KEYBOARD: i32 = 0x0000_0002;
        const VIRTUAL_KEYBOARD: i32 = -1;
        if flags & FLAG_SOFT_KEYBOARD != 0 || device_id == VIRTUAL_KEYBOARD {
            Self::Virtual
        } else {
            Self::Physical
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlatformEvent {
    Input(InputEvent),
    /// Key event whose native origin is known. A virtual key does not
    /// switch automatic focus highlights to traditional keyboard mode.
    KeyboardInput {
        event: KeyboardEvent,
        source: KeyboardInputSource,
    },
    /// Input with the time the platform recorded it. Velocity tracking and
    /// gesture timing use `time` instead of the delivery time, so a batch of
    /// historical samples delivered together keeps its real spacing.
    InputAt {
        input: InputEvent,
        time: incular_core::time::Instant,
        /// The host's own number for a pointer sample, which comes back with
        /// samples forwarded to a native view. Zero when it has none.
        embedder_id: u64,
    },
    /// A hover-capable device is added or removed at a known position.
    /// Does not synthesize an ordinary move or a pointer press.
    HoverDevice(HoverDeviceEvent),
    /// Position-free input for a window with a confirmed mouse lock.
    RelativeMouseMotion(RelativeMouseMotionEvent),
    /// Action chosen by a native software keyboard (for example Done, Next,
    /// or Search). Desktop backends normally express the same behavior as a
    /// physical Enter key, while mobile hosts can forward the IME action
    /// without manufacturing a keyboard event.
    TextInputAction(TextInputAction),
    /// The whole editing state from an input method without a connection ID.
    /// Offsets are UTF-8 byte offsets into `text`. The runtime applies the
    /// proposed state as a user edit, so input formatters run. Hosts with
    /// connection identity should use [Self::TextEditingStateForClient].
    TextEditingState(TextInputState),
    /// A whole editing state from a host that identifies the input connection.
    /// The runtime rejects it if that connection has since been retired.
    TextEditingStateForClient {
        client: TextInputClientId,
        state: TextInputState,
    },
    /// An IME action from a specific input connection, not a hardware key.
    TextInputActionForClient {
        client: TextInputClientId,
        action: TextInputAction,
    },
    /// A keyboard or IME event queued by an identified native text client.
    /// It is ignored if the connection is no longer the active editable one.
    TextInputForClient {
        client: TextInputClientId,
        input: InputEvent,
    },
    /// The host lost its editing snapshot and requests the active client's
    /// configuration and latest value again, without reopening the keyboard.
    RequestExistingTextInputState,
    /// The host already closed this exact input attachment.
    TextInputConnectionClosed(TextInputClientId),
    /// A lifecycle or native focus callback for an embedded view.
    PlatformView(PlatformViewHostEvent),
    Metrics(WindowMetrics),
    /// Complete normalized environment replacement produced by the native
    /// shell. Runtime dependency tracking decides which consumers invalidate.
    Environment(incular_config::RuntimeEnvironment),
    Lifecycle(PlatformLifecycle),
    ExternalDrag(ExternalDragEvent),
    /// A system undo or redo command for the focused text field (Flutter's
    /// `UndoManagerClient.handleUndo`), such as iOS's shake-to-undo or the
    /// undo button of the software keyboard.
    Undo(UndoDirection),
    /// A stage of a system predictive back gesture (Flutter's
    /// `flutter/backgesture` channel), such as Android 14's back swipe.
    BackGesture(BackGestureEvent),
    CloseRequested,
}

/// Lifecycle states native adapters can report without depending on the
/// runtime crate. Adapters may emit only the states their OS exposes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformLifecycle {
    Active,
    Inactive,
    Suspended,
    /// The OS reports that a previously suspended application is runnable
    /// again. Runtime maps this to `ApplicationLifecycle::Active` while keeping
    /// the native transition explicit at the platform boundary.
    Resumed,
    Stopping,
}
/// Native desktop window-system family for capability refinement.
///
/// This is a backend diagnostic/capability value, not a public native handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NativeWindowSystem {
    Win32,
    AppKit,
    X11,
    Wayland,
    /// A canvas element in a browser page (`wasm32` web host).
    Web,
    Other,
}
