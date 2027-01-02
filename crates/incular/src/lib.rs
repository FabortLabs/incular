#![doc = include_str!("../README.md")]

pub use incular_accessibility as accessibility;
pub use incular_animation as animation;
pub use incular_assets as assets;
/// Finds Bluetooth Low Energy devices and talks to them.
#[cfg(feature = "bluetooth")]
#[doc(inline)]
pub use incular_bluetooth as bluetooth;
pub use incular_config as config;
#[cfg(feature = "controls")]
pub use incular_controls as controls;
pub use incular_core as core;
pub use incular_core::licenses;
/// Clocks that work on every target; identical to `std::time` natively.
pub use incular_core::time;
pub use incular_core::{ComputeError, ComputeOptions, ComputeTask, IS_WEB, compute};
/// Framework diagnostics and documentation metadata.
pub mod foundation {
    pub use incular_core::{
        Category, DebugPrintBuffer, DocumentationIcon, ErrorDescription, ErrorDiagnostic,
        FlutterError, FlutterErrorConsole, FlutterErrorDetails, FlutterErrorHandler,
        FlutterStructuredErrorReporter, MalformedFlutterError, MalformedFlutterErrorKind, Summary,
        debug_print_current_stack,
    };
}
pub use incular_gestures as gestures;
pub use incular_image as image;
pub use incular_layout as layout;
pub use incular_macros::asset;
#[cfg(feature = "material")]
pub use incular_material as material;
pub use incular_navigation as navigation;
pub use incular_rendering as painting;
pub use incular_rendering as rendering;
pub use incular_runtime as runtime;
pub use incular_semantics as semantics;
pub use incular_svg as svg;
pub use incular_text as text;
pub use incular_widgets as widgets;
pub use incular_widgets::widget_previews;

#[cfg(any(
    feature = "desktop-host",
    feature = "web-host",
    feature = "mobile-host"
))]
#[doc(inline)]
pub use incular_platform::{
    background, badge, clipboard, device, files, haptics, icon_shortcuts, links, network,
    notifications, permissions, screen, share, store_review, web_auth,
};

/// Where the device is, once or as it moves.
#[cfg(feature = "location")]
#[doc(inline)]
pub use incular_location as location;

/// Checks the user by fingerprint or face.
#[cfg(feature = "biometrics")]
#[doc(inline)]
pub use incular_biometrics as biometrics;

/// The device's microphones, and sound that the app makes as it plays.
#[cfg(feature = "audio")]
#[doc(inline)]
pub use incular_audio as audio;

/// Opt-in native and browser embedded web content.
#[cfg(feature = "webview")]
pub use incular_webview as webview;

/// Motion and environmental sensors.
#[cfg(feature = "sensors")]
#[doc(inline)]
pub use incular_sensors as sensors;

/// The device's cameras: a preview, photos, and frames to look at.
#[cfg(feature = "camera")]
#[doc(inline)]
pub use incular_camera as camera;

/// The system's video and audio encoders and decoders, as streams.
#[cfg(feature = "codec")]
#[doc(inline)]
pub use incular_codec as codec;

/// Captures the screen: a stream of frames, or one screenshot.
#[cfg(feature = "screen-capture")]
#[doc(inline)]
pub use incular_screen_capture as screen_capture;

/// Markdown as widgets, cheap to extend while the text streams in.
#[cfg(feature = "markdown")]
#[doc(inline)]
pub use incular_markdown as markdown;

/// Video frames, on the GPU or in memory, and the widget that shows them.
#[cfg(feature = "video")]
#[doc(inline)]
pub use incular_video as video;

/// Lets an installed desktop app update itself.
#[cfg(feature = "updater")]
#[doc(inline)]
pub use incular_updater as updates;

/// Writes widgets to PDF files.
#[cfg(feature = "pdf")]
#[doc(inline)]
pub use incular_pdf as pdf;

/// Prints PDFs through the system's print window.
#[cfg(feature = "printing")]
#[doc(inline)]
pub use incular_printing as printing;

/// Keeps small secrets in the system's own store.
#[cfg(feature = "secrets")]
#[doc(inline)]
pub use incular_secrets as secrets;

/// Public scrolling policies and notifications.
///
/// Retained extent indexes, scrollbar geometry, and viewport configuration
/// are implementation details of the widget/runtime boundary and are kept
/// out of the application facade.
pub mod scroll {
    pub use incular_scroll::{
        BoundaryPhysics, ClampingScrollPhysics, DragStartBehavior, FixedExtentSliverMetrics,
        ItemPosition, ItemScrollController, ItemTarget, PageMetrics, PageMetricsUpdate,
        RedundantBoundaryRequest, ScrollAnimation, ScrollAnimationCompletion, ScrollController,
        ScrollControllerError, ScrollDecelerationRate, ScrollDeferredLoadingHeuristic,
        ScrollDriveMove, ScrollDriveSample, ScrollMetrics, ScrollNotification,
        ScrollNotificationContext, ScrollNotificationSubscription, ScrollNotificationType,
        ScrollPhysics, ScrollViewKeyboardDismissBehavior, Scrollability,
        SliverGeometryValidationError, SnapPhysics, apply_growth_direction_to_axis_direction,
    };
    pub use incular_widgets::{
        PersistentHeaderShowOnScreenConfiguration, RevealedOffset, ScrollIncrementCalculator,
        ScrollIncrementDetails, ScrollIncrementType, ScrollIntent, ShowOnScreen,
    };
}

/// Reactive values and owner-mounted asynchronous primitives. This namespace
/// keeps [`reactive::Effect`] and [`reactive::Action`] distinct from Incular's rendering and
/// widget types with the same conventional names.
pub mod reactive {
    pub use incular_macros::{Store, TypedForm};
    pub use incular_runtime::{
        Action, ActionDispatchError, ActionError, ActionState, Effect, Field, LatestTasks,
        LatestTasksError, Memo, Preferences, PreferencesError, Query, QueryCache, QueryError,
        QueryHandle, QueryPages, QueryState, ShowErrors, Store, StoreState, TextValue, TypedForm,
        TypedFormState,
    };
}

pub use incular_macros::translations;

/// Opts a public, zero-argument widget factory into native preview discovery.
///
/// Place this at module scope in a Cargo library's public module tree.
/// Supply an optional display title before the factory. The declaration
/// expands to a normal Rust function and does not run at startup.
///
/// ```
/// incular::widget_preview! {
///     "Greeting";
///     pub fn greeting() {
///         incular::widgets::Text::new("Hello").into()
///     }
/// }
/// ```
#[macro_export]
macro_rules! widget_preview {
    ($title:literal; pub fn $name:ident() $body:block) => {
        const _: &str = $title;
        $crate::widget_preview! { pub fn $name() $body }
    };
    (pub fn $name:ident() $body:block) => {
        pub fn $name() -> $crate::widgets::Widget $body
    };
}

/// Application-facing DevTools logging. Records appear in the DevTools
/// Console when the `devtools` feature is enabled and are dropped otherwise.
pub mod devtools {
    pub use incular_runtime::{LOG_MESSAGE_LIMIT, LOG_QUEUE_CAPACITY, LogLevel, log};
}

/// High-level application testing tools. These drive Incular's normalized
/// input/event path in-process and capture rendered application frames without
/// injecting OS input or capturing the desktop.
pub mod testing {
    pub use incular_runtime::{PointSpace, Screenshot, Simulation, SimulationError};
    /// An app without a window for `#[test]` functions, and checks against
    /// saved pictures that agree on every system.
    #[cfg(feature = "testing")]
    pub use incular_testing::{
        Comparison, Picture, PictureCheck, Pictured, TestApp, Tolerance, assert_matches_image,
    };

    /// Evaluates the mounted view without asking the caller to supply pixels.
    /// Text contrast uses an offscreen WGPU capture of the last painted
    /// retained application frame. Semantic-only requests do not read the GPU.
    #[cfg(all(not(target_arch = "wasm32"), feature = "desktop-host"))]
    pub fn flutter_accessibility_evaluations(
        runtime: &mut incular_runtime::Runtime,
        renderer: &mut incular_wgpu::WgpuRenderer,
        parameters: &std::collections::HashMap<String, String>,
    ) -> Result<
        incular_runtime::FlutterAccessibilityEvaluationResult,
        incular_runtime::FlutterAccessibilityEvaluationError,
    > {
        runtime.flutter_accessibility_evaluations_from_current_frame(parameters, |scene| {
            let frame = renderer.capture_layer_image(scene)?;
            Screenshot::from_rgba8(frame.width, frame.height, frame.rgba8)
                .map_err(|error| error.to_string())
        })
    }
}

/// Motion: `.motion()` states, presence, layout and shared elements; `.transition()`;
/// `.animate()` chains; drag, drop and reorder; `with_transition` transactions and
/// `view_transition`. The prelude brings the extension traits and the common functions;
/// the vocabulary types (`Pose`, `Presence`, `Move`, ..) live here.
pub mod motion {
    pub use incular_widgets::motion::*;
    pub use incular_widgets::{TransitionExt, Transitionable};
}

/// Common application-facing types for the initial native UI slice.
pub mod prelude {
    // Canvas text recording is an extension so rendering stays independent of shaping.
    pub use incular_widgets::CanvasTextExt;

    pub use incular_core::PointerScrollEvent;
    // Motion: the extension traits and the functions every app reaches for.
    pub use incular_animation::{
        AnimationController, AnimationStatus, BoundedFrictionSimulation, ClampedSimulation, Curve,
        CurveBlend, CurveChain, Curves, FrictionSimulation, GravitySimulation,
        ScrollSpringSimulation, Simulation, SpringDescription, SpringSimulation, SpringType,
        Tolerance, Tween, TweenSegment, TweenSequence, TweenValue,
    };
    pub use incular_widgets::TransitionExt;
    pub use incular_widgets::motion::{
        DndExt, MotionExt, ReorderExt, Spring, Transition, ViewTransitionExt, ms, view_transition,
        with_transition, without_transition,
    };
    // Flutter's animation graph, tweens and frame scheduler.
    pub use incular_animation::{
        AlwaysStoppedAnimation, AnimatableExt, AnimationSource, AnimationStyle, CompoundAnimation,
        ConstantTween, CurveTween, CurvedAnimation, DoubleAnimation, DrivenAnimation,
        FrameCallbackId, ProxyAnimation, RepeatOptions, ReverseAnimation, ReverseTween, StepTween,
        Ticker, TrainHoppingAnimation, add_persistent_frame_callback, add_post_frame_callback,
        always_complete, always_dismissed, animation_max, animation_mean, animation_min,
        cancel_frame_callback, schedule_frame, schedule_frame_callback,
        schedule_frame_callback_with_request,
    };
    // Flutter's named tweens.
    pub use incular_animation::{ColorTween, IntTween, Matrix4Tween, RectTween, SizeTween};
    // Route observation, focus order, application-wide shortcuts, inherited
    // notifiers, text context menus and typed restorable values.
    pub use incular_config::MediaQueryEdges;
    pub use incular_config::{
        Alignment, AlignmentDirectional, ApplicationDefaults, Axis, AxisDirection,
        BoxConstraintValidationError, Brightness, CalendarDate, ClockTime, Constraints,
        ContentSensitivity, CrossAxisAlignment, DateStyle, DisplayFeature, DisplayFeatureState,
        DisplayFeatureType, EdgeInsets, EdgeInsetsDirectional, FlexFit, Formats, FractionalOffset,
        InputCapabilities, Locale, LocaleResolver, LocalizationCatalog, LocalizationError,
        LocalizedMessage, MainAxisAlignment, MainAxisSize, PluralCategory, PluralForms,
        RuntimeEnvironment, TextDirection, TransientPresentation, TransientRole, TransparencyMode,
        VerticalDirection, ViewConstraints, WidgetDefaults, WindowSizePolicy, WrapAlignment,
        WrapCrossAlignment,
    };
    pub use incular_core::{
        BACK_POINTER_BUTTON, BitField, ChangeImpact, ChangeNotifier, ChangeNotifierSubscription,
        Code, Color, ColorSpace, ColorSwatch, DebugPrintBuffer, DiagnosticCallback, DiagnosticEnum,
        DiagnosticFailure, DiagnosticLevel, DiagnosticValue, DiagnosticsProperty,
        DiagnosticsTreeStyle, DirtyFlags, FORWARD_POINTER_BUTTON, FloatColor, HslColor, HsvColor,
        ImeEvent, InputEvent, Invalidation, Key, KeyState, KeyboardEvent, KeyboardKey, Lerp,
        LocalKey, Location, Modifiers, NamedKey, NormalizedPressure, ObjectKey, Offset,
        PRIMARY_POINTER_BUTTON, PointerContactMetadata, PointerDeviceKind, PointerPhase,
        PointerSampleMetadata, Rect, RestorationKey, RestorationKeyError, RestorationScope,
        SECONDARY_POINTER_BUTTON, Size, StylusMetadata, StylusOrientation, TERTIARY_POINTER_BUTTON,
        TrackpadGesture, TrackpadGestureKind, TrackpadGesturePhase, Transform as AffineTransform,
        UniqueKey, ValueKey, ValueNotifier, WindowResizeDirection, additional_pointer_button_mask,
        debug_double_precision, debug_format_double, debug_print_synchronously, debug_word_wrap,
        describe_enum, describe_legacy_enum, set_debug_double_precision,
    };
    pub use incular_gestures::{
        FocusExtent, FocusRect, PointerRouteError, PointerRouteErrorHandler, PointerRouteId,
        PointerRouter, RoutedPointerEvent, WeakPointerRouter,
    };
    pub use incular_image::{
        AnimatedWebpDecoder, AnyImageProvider, AssetBundleImageKey, AssetImage, DecodedImage,
        DecodedImageFrame, EncodedImageDecoder, ExactAssetImage, FileImage, ImageAssetBundle,
        ImageCache, ImageCacheDiagnostics, ImageChunkEvent, ImageChunkListener,
        ImageChunkSubscription, ImageConfiguration, ImageDecodeCompletion, ImageError,
        ImageErrorListener, ImageFrameCodec, ImageFrameDemand, ImageHandle, ImageId, ImageInfo,
        ImageListener, ImageLoadState, ImagePlayback, ImagePlaybackIdleSubscription,
        ImagePlaybackKeepAlive, ImagePlaybackSubscription, ImageProvider, ImageResizeOptions,
        ImageSource, ImageStream, ImageStreamCompleter, ImageStreamListener,
        ImageStreamSubscription, MemoryImage, ResizeImage, ResizeImageKey, ResizeImagePolicy,
        WeakImagePlayback, decode_image_from_list,
    };
    pub use incular_image::{
        NetworkImage, NetworkImageLoader, NetworkImageOptions, NetworkImageRequest,
    };
    #[cfg(not(target_arch = "wasm32"))]
    pub use incular_image::{NetworkImageHttpClient, NetworkImageJob, NetworkImageResponse};
    pub use incular_macros::asset;
    /// `#[derive(Routes)]` and `#[derive(RouteParam)]`, next to the traits.
    pub use incular_macros::{RouteParam, Routes};
    /// `#[derive(Store)]` and `#[derive(TypedForm)]`, next to the
    /// [`Store`](struct@Store) and [`TypedForm`](struct@TypedForm) types.
    pub use incular_macros::{Store, TypedForm};
    pub use incular_navigation::{
        AppRouter, BackDispatchReport, BackDispatcher, BottomSheet, DeclarativePagesError,
        DelegatedTransition, Dialog, GeneralDialog, GeneralDialogError, HeroController,
        HeroControllerScope, InitialRouteError, InitialRouteErrorKind, InitialRouteReport,
        InitialRouteWarning, LocalHistoryEntry, ModalBarrier, NAVIGATOR_SNAPSHOT_FORMAT_VERSION,
        NavigationEvent, NavigationRestoreReport, Navigator, NavigatorObserver,
        NavigatorObserverCallbacks, NavigatorPopResultError, NavigatorRestoration,
        NavigatorSnapshot, Overlay, OverlayEntry, OverlayEntryLifecycleError, OverlayInsertError,
        OverlayInsertPosition, Page, PageRouteBuilder, PendingRoute, PopDecision, PopResult,
        RawDialogRoute, RestorableNavigationError, RestorableRoute, RestorableRouteBuildError,
        RestorableRouteFuture, RestorableRouteFutureError, RestorableRouteId,
        RestorableRouteIdError, RestorableRouteRegistrationError, Route, RouteBarrierBuilder,
        RouteBarrierDetails, RouteError, RouteLifecycle, RouteLifetime, RouteLifetimeSubscription,
        RouteParam, RoutePresentation, RouteRegistry, RouteRestorationId, RouteResult,
        RouteScopeKey, RouteScopeKeyError, RouteSettings, RouteTransition, Routes,
    };
    pub use incular_navigation::{ModalRoute, RouteAware, RouteAwareCallbacks, RouteObserver};
    #[cfg(any(
        feature = "desktop-host",
        feature = "web-host",
        feature = "mobile-host"
    ))]
    pub use incular_platform::{
        AdvancedInputCapabilities, ApplicationActivation, ApplicationBadge,
        ApplicationServiceCapabilities, ApplicationShellError, ApplicationShellFeature,
        ApplicationSwitcherDescription, CapabilitySupport, ClipboardCapabilities, ClipboardError,
        ClipboardWriteReport, ContentSensitivityBackend, ContentSensitivityCapability,
        ContentSensitivityNoOpReason, ContentSensitivityOutcome, CursorGrabMode, DataTransfer,
        DataTransferCapabilities, DeviceOrientation, DisplayId, DisplayPlacementArea,
        DisplayPlacementCapabilities, DisplaySnapshot, DocumentActivation, DocumentDescriptor,
        ExternalDragEvent, ExternalDragPhase, ExternalDragResponse, FileContentType,
        FileContentTypeKind, FileDialogCapabilities, FileDialogError, FileDialogFilter,
        FileDialogFilterId, FileDialogKind, FileDialogOption, FileDialogOptions,
        FileDialogValidationError, FileExtension, FrameRate, FrameRatePreference, Fullscreen,
        GlobalShortcutChord, GlobalShortcutChordError, GlobalShortcutError, GlobalShortcutId,
        HidingContentSensitivityBackend, InvalidFrameRate, LaunchActivation,
        LogicalDisplayPosition, LogicalScreenPosition, LogicalScreenRect, LogicalSizeLimits,
        LogicalSizeLimitsError, LogicalWindowPosition, LogicalWindowPositionError, MediaType,
        MemoryContentSensitivityBackend, MemoryTextInputAdapter, NativeMenuCapabilities,
        NativeOperationCompletion, NativeRequestId, NoopContentSensitivityBackend,
        PhysicalDisplayPosition, PhysicalScreenPosition, PhysicalScreenRect, PlatformCapabilities,
        PlatformOperationError, PlatformOperationErrorKind, PlatformOperationResult,
        PointerMetadata, RelativeMouseMotionEvent, SingleInstancePolicy, SingleInstancePolicyError,
        SystemUiMode, SystemUiOverlay, TaskbarDockState, TaskbarProgress, TaskbarProgressError,
        TextCapitalization, TextInputAction, TextInputAdapter, TextInputClientId, TextInputCommand,
        TextInputConfiguration, TextInputState, TextInputTraits, TextInputType, TransferData,
        TransferDataError, TransferFormat, TransferFormatCapabilities, TransferImage, TransferItem,
        TransferOperation, TransferOperations, TransferReadRequest, TransferRepresentation,
        TransientSurfaceCapabilities, TrayItemId, TrayItemPresentation, UrlActivation,
        UserAttentionType, WindowCommand, WindowControlCapabilities, WindowEvent, WindowEventKind,
        WindowFocusDirection, WindowFocusEvent, WindowIcon, WindowIconError, WindowId, WindowKind,
        WindowLevel, WindowLifecycle, WindowObservedState, WindowOperation, WindowOptions,
        WindowOptionsError, WindowPlacement, WindowRequestedState,
    };
    pub use incular_rendering::ExternalTexture;
    pub use incular_rendering::{
        ArcToPointOptions, AtlasSprite, BackdropKey, BlendMode, Border as RenderBorder, Brush,
        Canvas, CanvasImagePaint, CanvasLayerPaint, ClipOp, ColorFilter, ColorMatrix, CornerRadii,
        Decoration, DisplayList, DropShadowEffect, Effect, EffectChain, FillRule, FilterQuality,
        GaussianBlur, GradientId, GradientStop, GradientStops, GradientStopsError, ImageSampling,
        LineCap, LineJoin, LinearGradient, Paint, PaintStyle, Path, PathBuilder, PathId, PointMode,
        RRect, RSTransform, RadialGradient, RawAtlasError, Shader, Shadow, Stroke, SweepGradient,
        blend_premultiplied,
    };
    pub use incular_rendering::{PathBooleanError, PathOperation};
    pub use incular_rendering::{PathMetric, PathMetrics, PathTangent};
    pub use incular_rendering::{VertexMode, Vertices, VerticesError};
    /// `localStorage` persistence, which all tabs of a site share.
    #[cfg(target_arch = "wasm32")]
    pub use incular_runtime::BrowserRestorationStore;
    /// The context of an application's root builder, which can also start
    /// tasks and open windows. Everything below the root builds with a
    /// [`BuildContext`].
    pub use incular_runtime::BuildContext as AppContext;
    /// Browser targets have no Tokio runtime.
    #[cfg(not(target_arch = "wasm32"))]
    pub use incular_runtime::TokioHandle;
    pub use incular_runtime::{
        AccessibilityDiagnostics, Application, ApplicationDiagnostics, ApplicationLifecycle,
        AsyncState, AsyncValue, BudgetStatistics, ClaimedRestorationScope, EditingDiagnostics,
        FileRestorationStore, FocusDiagnostics, FrameHistory, FrameRecord, FrameStatistics,
        GpuSample, HardwareKeyHandlerError, InMemoryRestorationStore, KeyMessage,
        KeyMessageHandlerError, LastWindowPolicy, LatestTasks, LatestTasksError, Memo,
        NativeOperationCompletionStatus, NativeOperationRequest, NativeWindowCommand,
        OutletAttachError, OutletError, OutletId, OutletPlacement, PendingRestorationScope,
        PerformanceHub, PerformanceSnapshot, Preferences, PreferencesError, ProfilerMode, Query,
        QueryCache, QueryError, QueryHandle, QueryPages, QueryState, RenderFrameMetrics,
        Restorable, RestorableWindowFactory, RestorationConfig, RestorationDiagnostics,
        RestorationHandle, RestorationHandoffError, RestorationMigration,
        RestorationOwnershipConflict, RestorationRelocationError, RestorationStore,
        RestorationStoreError, RouteFocusOwner, RouteFocusState, RouteOutlet, RouteOutletObservers,
        RouteTaskBinding, Runtime, RuntimeDiagnostics, RuntimeErrorReport, SchedulerCounters,
        ShowErrors, Signal, Store, Task, TaskFailure, TaskHandle, TaskScope, TextValue, TypedForm,
        UiDispatcher, UndoHistoryController, UndoHistoryState, WindowCommandEnqueueError,
        WindowDiagnostics, WindowError, WindowFocusSubscription, WindowHandle, WindowOpener,
        WindowPlacementError, WindowRestorationId,
    };
    pub use incular_runtime::{Action, ActionDispatchError, ActionError, ActionState};
    #[cfg(any(
        feature = "desktop-host",
        feature = "web-host",
        feature = "mobile-host"
    ))]
    pub use incular_runtime::{
        ActivationRouteBridge, ApplicationActivationService, ApplicationActivationSubscription,
        ApplicationShellService, FileDialogRequest, FileDialogService, GlobalShortcutRegistration,
        GlobalShortcutRegistrationRequest, GlobalShortcutService,
        GlobalShortcutUnregistrationRequest, TrayItemHandle,
    };
    pub use incular_runtime::{FirstFrameController, FocusKeySubscription};
    pub use incular_runtime::{
        RestorableBool, RestorableBoolN, RestorableDateTime, RestorableDateTimeN, RestorableDouble,
        RestorableDoubleN, RestorableEnum, RestorableEnumError, RestorableEnumN, RestorableInt,
        RestorableIntN, RestorablePropertyDisposed, RestorableString, RestorableStringN,
        RestorableTextEditingController, RestorableValueAccessError, RestorationDateOutOfRange,
        RestorationDateTime, RestorationPropertyRegistry, RestorationRegistrationError,
    };
    pub use incular_semantics::{
        AccessibilityFocusBlockType, CustomSemanticsSortKey, OrdinalSortKey, Role as SemanticRole,
        SemanticAction, SemanticActionKind, SemanticNodeId, SemanticState,
        SemanticValidationResult, SemanticsDiagnostics, SemanticsInputType, SemanticsTree,
    };
    pub use incular_text::{
        EditableText as TextEditingModel, FontFamily, FontFeature, FontStyle, FontVariation,
        FontWeight, IconData, LineHeight, RichText, SelectionChangedCause, StrutStyle,
        TextAffinity, TextAlign, TextBaseline, TextCaretPosition, TextDecoration,
        TextDecorationStyle, TextEditingController, TextEditingValue, TextHeightBehavior,
        TextLayoutOptions, TextLeadingDistribution, TextMetricAdjustment, TextOverflow, TextRange,
        TextScaler, TextSelection, TextShadow, TextSpan, TextStyle, TextStyleApply, TextWidthBasis,
        WidgetSpan, lerp_font_variations,
    };
    pub use incular_widgets::BuildContext;
    pub use incular_widgets::ModalBarrier as ModalBarrierWidget;
    pub use incular_widgets::Property;
    pub use incular_widgets::TextureFrameNotifier;
    pub use incular_widgets::UndoHistoryController as WidgetUndoHistoryController;
    pub use incular_widgets::extensions::ExternalDropTarget;
    pub use incular_widgets::{
        AlignmentDirectionalTween, AlignmentTween, BorderRadiusTween, BorderTween,
        BoxConstraintsTween, CapturedThemes, CharacterActivator, ContextMenuButtonItem,
        ContextMenuButtonItemUpdate, ContextMenuButtonKind, ContextMenuButtonType,
        ContextMenuController, DecorationTween, EdgeInsetsDirectionalTween, EdgeInsetsTween,
        EditableTextContextMenuBuilder, FocusOrder, InheritedNotifier, LerpTween, LogicalKeySet,
        PrioritizedIntents, RegistryActivator, ShortcutBinding, ShortcutRegistrar,
        ShortcutRegistry, ShortcutRegistryEntry, ShortcutRegistryError, TextContextMenu,
        TextSelectionToolbarAnchors, TextStyleTween,
    };
    pub use incular_widgets::{
        AutomaticNotchedShape, BoxRadialGradient, BoxSweepGradient, CircularNotchedRectangle,
        NotchedShape,
    };
    pub use incular_widgets::{
        BorderRadiusGeometry, BorderRadiusResolutionError, EllipticalRoundedRect, FittedSizes,
        apply_box_fit, position_dependent_box,
    };
    pub use incular_widgets::{
        DefaultWidgetsLocalizations, WidgetsLocalizations, debug_check_has_media_query,
        debug_check_has_table, debug_check_has_widgets_localizations,
        debug_children_have_duplicate_keys, debug_items_have_duplicate_keys,
        debug_widget_builder_value,
    };
    pub use incular_widgets::{DisposableBuildContext, DisposableBuildContextError};
    pub use incular_widgets::{
        GlobalObjectKey, MountedState, StateSetter, StateSetterError, StatefulBuilder, SystemSound,
        SystemSoundType, UniqueWidget,
    };
    pub use incular_widgets::{
        KeyEventResult, OptionalBorderRadiusTween, OptionalBorderTween, UnfocusDisposition,
    };
    pub use incular_widgets::{
        LayoutChildError, LayoutRelayout, OverflowBarAlignment, OverflowBoxFit,
    };
    pub use incular_widgets::{RadioClient, RadioGroupRegistry, RawRadioState};
    pub use incular_widgets::{RedoTextIntent, SelectAllTextIntent, UndoTextIntent};
    pub use incular_widgets::{local, widgets};
    // Developer-experience layers: chainable modifiers, effect chains and
    // responsive breakpoints.
    pub use incular_widgets::extensions::{
        Animate, AnimateExt, AnimateRepeat, Breakpoint, Condition, ResponsiveBreakpoints,
        ResponsiveBreakpointsData, ResponsiveRowColumn, ResponsiveScaledBox, ResponsiveValue,
        ResponsiveVisibility, WidgetExt,
    };
    // Explicit animation builders, the transition controllers and Flutter's
    // `RelativeRect`.
    pub use incular_widgets::{
        AbsorbPointer, ActionContext, ActionDispatchInvocation, ActionDispatcher,
        ActionInvocationPhase, ActionListener, ActionLookupError, ActionOutput,
        ActionOverrideIntentError, ActionOverrideInvocation, ActionResult, ActionScope, Actions,
        ActivateIntent, Align, AlignTransition, AnimatedAlign, AnimatedContainer,
        AnimatedCrossFade, AnimatedDefaultTextStyle, AnimatedFractionallySizedBox, AnimatedGrid,
        AnimatedGridController, AnimatedItem, AnimatedItemBuilder, AnimatedItemPhase, AnimatedList,
        AnimatedListController, AnimatedModalBarrier, AnimatedOpacity, AnimatedPadding,
        AnimatedPhysicalModel, AnimatedPositioned, AnimatedPositionedDirectional,
        AnimatedRemovedItemBuilder, AnimatedRotation, AnimatedScale, AnimatedSize, AnimatedSlide,
        AnimatedSwitcher, AnimatedTransitionBuilder, AnnotatedRegion, ApplicationBootstrapHost,
        ApplicationBootstrapOptions, ApplicationBootstrapSpec, AspectRatio, AsyncSnapshot,
        AsyncSnapshotDataError, AsyncWidgetBuilder, AutocompleteAsyncOptionsBuilder,
        AutocompleteHighlightedOption, AutocompleteSubmitController, AutofillContextAction,
        AutofillGroup, AutomaticKeepAlive, AutomaticKeepAliveClient,
        AutomaticKeepAliveClientController, AutovalidateMode, AuxiliaryViewError,
        AuxiliaryViewHandle, AuxiliaryViewHost, AuxiliaryViewOutcome, AuxiliaryViewRequest,
        BackButtonDispatcher, BackButtonListener, BackCallbackSubscription, BackHandlerResult,
        BackRegistration, Banner, BannerLocation, Baseline, BasicRouterDelegate, Border,
        BorderComposition, BorderDirectional, BorderRadius, BorderRadiusDirectional, BorderSide,
        BorderStyle, BoxBorder, BoxBorderLayer, BoxBorderOutline, BoxBorderStack, BoxDecoration,
        BoxFit, BoxLinearGradient, BoxShadow, BoxShape, Builder, ButtonActivateIntent,
        CacheExtentStyle, CallbackAction, CallbackShortcuts, Center, ChangeReportingBehavior,
        CheckedModeBanner, ChildBackButtonDispatcher, ChildVicinity, ClipOval, ClipPath, ClipRRect,
        ClipRSuperellipse, ClipRect, ClipShape, ClosureRouteInformationParser, ColorFiltered,
        ColoredBox, Column, Command, CommandId, ConnectionState, ConstrainedBox,
        ConstraintsTransformBox, ConstraintsTransformPreset, Container, CreateRectTween,
        CrossFadeState, CustomClipper, CustomFocusTraversalPolicy, CustomMultiChildLayout,
        CustomPaint, CustomPaintCacheHintError, CustomPainter, CustomPainterSemantics,
        CustomScrollView, CustomSingleChildLayout, DecoratedBox, DecoratedBoxTransition,
        DecoratedShapeBox, DecoratedSliver, DecorationImage, DecorationImageErrorHandler,
        DecorationImageSource, DecorationPosition, DefaultAssetBundle, DefaultSelectionStyle,
        DefaultTextHeightBehavior, DefaultTextParagraph, DefaultTextStyle,
        DefaultTextStyleTransition, DeviceOrientationBuilder, DiagonalDragBehavior,
        DirectionalFocusIntent, Directionality, DismissDirection, DismissIntent, DismissMenuAction,
        DismissUpdateDetails, Dismissible, DisplayFeatureSubScreen, DragAnchorStrategy,
        DragBoundary, DragBoundaryDelegate, DragDropContext, DragEndDetails, DragStartDetails,
        DragTarget, DragTargetDetails, DragUpdateDetails, Draggable, DraggableAnimationStep,
        DraggableDetails, DraggableNotificationSubscription, DraggableScrollableActuator,
        DraggableScrollableController, DraggableScrollableNotification, DraggableScrollableSheet,
        DraggableScrollableState, DraggableSheetDelta, DraggableSheetExtent,
        DraggableSizeAnimation, DraggableSnap, DraggableSnapTarget, DualTransitionBuilder,
        EditableText, EditableTextController, ErrorWidget, ExcludeFocus, ExcludeFocusTraversal,
        Expanded, Expansible, ExpansibleController, FadeInImage, FadeInImageTransition,
        FadeTransition, FittedBox, Flex, Flexible, Flow, FlowDelegate, FlowPaintingContext,
        FlutterLogo, FlutterLogoDecoration, FlutterLogoLayout, FlutterLogoStyle, Focus,
        FocusManager, FocusNode, FocusScope, FocusScopeNode, FocusTraversalCandidate,
        FocusTraversalGroup, FocusTraversalOrder, FocusTraversalPolicy, FocusTraversalRequest,
        FocusableActionDetector, Form, FormController, FormField, FormFieldState, FormState,
        FractionalTranslation, FractionallySizedBox, FutureBuilder, GestureDetector,
        GestureRecognizer, GestureRecognizerFactory, GestureRecognizerFactoryError,
        GestureRecognizerFactoryWithHandlers, GlowingOverscrollIndicator, GridPaper, GridView,
        Hero, HeroAnimatedShuttleBuilder, HeroAnimatedShuttleContext, HeroFlightDirection,
        HeroFlightShuttleBuilder, HeroMode, HeroPlaceholderBuilder, HeroRectTween,
        HeroShuttleContext, HeroTag, Icon, IconTheme, IgnoreBaseline, IgnorePointer, Image,
        ImageErrorBuilder, ImageFiltered, ImageFrameBuilder, ImageIcon, ImageLoadingBuilder,
        ImageRepeat, IndexedSliver, IndexedStack, InheritedModel, InheritedModelData, Intent,
        InteractiveViewer, InteractiveViewerViewport, InvalidChildVicinity, ItemPosition,
        ItemScrollController, ItemTarget, Keep, KeepAlive, KeepAliveHandle, KeepAliveNotification,
        KeepAliveRegistry, KeyboardListener, KeyedSubtree, LayoutBuilder,
        LayoutChangedNotification, LayoutChildId, LayoutId, LimitedBox, ListBody, ListView,
        ListWheelScrollView, ListWheelViewport, Listener, ListenerCallbacks, Localizations,
        LogicalShortcutKey, LongPressDraggable, LookupBoundary, MatrixTransition, MediaQuery,
        MediaQueryData, MemoryRouteInformationProvider, MenuController, MenuControllerClose,
        MenuControllerDelegate, MenuControllerOpen, MetaData, MouseCursor, MouseRegion,
        MouseRegionCallbacks, MultiChildLayoutContext, MultiChildLayoutDelegate,
        NavigationBackButtonDispatcher, NavigationNotification, NavigationNotificationKind,
        NavigationNotificationListener, NavigationNotificationSubscription, NavigationToolbar,
        NavigatorPopHandler, NavigatorPopHandlerController, NestedScrollView,
        NoopAuxiliaryViewHost, NoopWindowChromeSink, Notification, NotificationDispatcher,
        NotificationListener, Offstage, Opacity, OptionsViewOpenDirection, OrderedTraversalPolicy,
        Orientation, OrientationBuilder, OutlinedBorder, OutlinedBorderLerpError, OverflowBar,
        OverflowBox, OverlayHost, OverlayPortal, OverlayPortalController, Padding, PageController,
        PageControllerError, PageMetrics, PageMetricsUpdate, PageReadError, PageStorage,
        PageStorageBucket, PageStorageIdentifier, PageStorageKey, PageView, PanAxis, PathView,
        PerformanceOverlay, PerformanceOverlayOption, PersistentHeaderShowOnScreenConfiguration,
        PhysicalModel, PhysicalShape, PinnedHeaderSliver, Placeholder,
        PlatformRouteInformationProvider, PointerSignalResolver, PopAttempt, PopScope,
        PopScopeController, Positioned, PositionedDirectional, PositionedTransition, PreferredSize,
        PrimaryScrollController, ProviderImage, RadioGroup, Radius, RawAutocomplete,
        RawGestureDetector, RawGestureDetectorDiagnostics, RawImage, RawMenuAnchor,
        RawMenuAnchorGroup, RawMenuOverlayInfo, RawPointerEvent, RawRadio, RawScrollbar,
        RawScrollbarGeometry, RawScrollbarOrientation, RawScrollbarStyle, RawTooltip,
        RawTooltipBuilder, RawTooltipController, RawTooltipDurations, RawTooltipTriggerMode,
        RawTooltipVisibility, ReadingOrderTraversalPolicy, RectDragBoundary,
        RelativePositionedTransition, RemovePadding, ReorderableDelayedDragStartListener,
        ReorderableDragStartListener, ReorderableList, RepaintBoundary, RepeatMode,
        RepeatingAnimationBuilder, RepeatingAnimationWidgetBuilder, RootBackButtonDispatcher,
        RootRestorationScope, RotatedBox, RotationTransition, RoundedCircleOutline,
        RoundedRectangleBorder, RoundedSuperellipseBorder, RouteHistoryTask, RouteInformation,
        RouteInformationListener, RouteInformationParser, RouteInformationProvider,
        RouteInformationReportingType, RouteInformationSubscription, RouteWork, Router,
        RouterConfig, RouterData, RouterDelegate, RouterDelegateListener,
        RouterDelegateSubscription, RouterError, RouterHistory, Row, SafeArea, ScaleTransition,
        ScopedActionDispatcher, ScrollAwareContext, ScrollAwareImageProvider, ScrollAxisModifier,
        ScrollBehavior, ScrollCacheExtent, ScrollConfiguration, ScrollController,
        ScrollControllerError, ScrollMetrics, ScrollNotification, ScrollNotificationContext,
        ScrollNotificationObserver, ScrollNotificationSubscription, ScrollNotificationType,
        ScrollPhysics, ScrollViewKeyboardDismissBehavior, ScrollbarCursorState,
        ScrollbarPaintError, ScrollbarPainter, ScrollbarPainterStyle, SelectableRegion, Semantics,
        SemanticsAnnouncementError, SemanticsAnnouncementHost, SemanticsAnnouncer,
        SensitiveContent, SensitiveContentHost, ShapeBorder, ShapeDecoration, SharedAppData,
        SharedAppDataKey, SharedAppDataStore, ShortcutActivator, ShortcutKey, ShortcutScope,
        ShortcutTrigger, Shortcuts, ShrinkWrappingViewport, SingleActivator,
        SingleChildLayoutDelegate, SingleChildScrollView, SizeChangedLayoutNotification,
        SizeChangedLayoutNotifier, SizeTransition, SizedBox, SizedOverflowBox, SlideTransition,
        Sliver, SliverAnimatedGrid, SliverAnimatedGridController, SliverAnimatedList,
        SliverAnimatedListController, SliverAnimatedOpacity, SliverChildBuilderDelegate,
        SliverChildDelegate, SliverChildListDelegate, SliverConstrainedCrossAxis,
        SliverConstraints, SliverCrossAxisExpanded, SliverCrossAxisGroup, SliverEnsureSemantics,
        SliverFadeTransition, SliverFillRemaining, SliverFillViewport, SliverFixedExtentList,
        SliverFloatingHeader, SliverGrid, SliverGridDelegate, SliverGridGeometry, SliverGridLayout,
        SliverGridRegularTileLayout, SliverGrowthDirection, SliverLayout, SliverLayoutBuilder,
        SliverList, SliverMainAxisGroup, SliverOffstage, SliverOpacity, SliverOverlapAbsorber,
        SliverOverlapHandle, SliverOverlapInjector, SliverPadding, SliverPersistentHeader,
        SliverPrototypeExtentList, SliverReorderController, SliverReorderableList,
        SliverResizingHeader, SliverSafeArea, SliverSemantics, SliverToBoxAdapter,
        SliverUserScrollDirection, SliverVariedExtentList, SliverVisibility, SnapshotController,
        SnapshotMode, SnapshotPainter, SnapshotPainterHandle, SnapshotWidget, Spacer,
        SparseTableError, Stack, StadiumBorder, StarBorder, StarBorderError, StarBorderUpdate,
        StatusTransitionWidget, StreamAlreadyListened, StreamBuilder, StreamBuilderBase,
        StreamEvent, StretchEffect, StretchingOverscrollIndicator, StringRouteInformationParser,
        Svg, SvgColors, SvgPicture, SystemContextMenu, Table, TableBorder, TableCell,
        TableCellVerticalAlignment, TableColumnWidth, TableRow, TableRowLengthError, TapRegion,
        TapRegionCallbacks, TapRegionGroupId, TapRegionSurface, Text, TextFieldTapRegion,
        TextInputActionHint, TextInputTypeHint, Texture, TextureAlreadyRegistered,
        TextureRegistration, TextureRegistry, TickerMode, TickerModeData,
        TickerModeEnabledNotifier, TickerModeValuesNotifier, TileMode, Title, TitleController,
        TitleData, TitleError, ToolbarOptions, TooltipAnimationBuilder, TooltipComponentBuilder,
        TooltipDurations, TooltipPositionContext, TooltipPositionDelegate, TooltipTriggerMode,
        TooltipVisibility, Transform, TransformationController, TraversalDirection,
        TraversalEdgeBehavior, TreeRowAnimation, TreeSliver, TreeSliverController,
        TreeSliverIndentation, TreeSliverNode, TreeSliverNodeId, TweenAnimation,
        TweenAnimationBuilder, TweenAnimationWidgetBuilder, TwoDimensionalChildDelegate,
        TwoDimensionalChildLayout, TwoDimensionalConstraints, TwoDimensionalScrollDelta,
        TwoDimensionalScrollView, TwoDimensionalScrollable, TwoDimensionalViewport,
        TwoDimensionalViewportLayout, TwoDimensionalViewportParentData, UiCompleter, UiFuture,
        UiStream, UiStreamController, UiStreamSubscription, UnconstrainedBox, UndoHistory,
        UndoHistoryOptions, UndoHistoryValue, UnmanagedRestorationScope, View, ViewAnchor,
        ViewAnchorController, ViewAnchorData, ViewAnchorSubscription, ViewCollection,
        ViewController, ViewData, ViewEvent, ViewId, ViewLifecycle, ViewMetrics, ViewSubscription,
        Viewport, Visibility, VoidCallbackAction, VoidCallbackIntent, WheelChildDelegate,
        WheelChildLayout, WheelLayout, WheelMatrix, WheelProjection, Widget,
        WidgetOrderTraversalPolicy, WidgetsApp, WidgetsAppController, WidgetsAppData,
        WidgetsAppRouterOptions, WillPopScope, WindowChromeSink, WindowController, WindowDelegate,
        WindowDragRegion, WindowOpenError, WindowPositioner, WindowPositionerAnchor,
        WindowPositionerConstraintAdjustment, WindowRegistry, WindowResizeRegion, WindowScope,
        WindowScopeData, Wrap, lerp_outlined_border, normalize_route_location,
    };
    pub use incular_widgets::{
        AnimatedBuilder, Listenable, ListenableBuilder, OpacityController, RelativeRect,
        RotationController, ScaleController, TransitionBuilder, TranslationController,
        ValueListenable, ValueListenableBuilder,
    };
    pub use incular_widgets::{
        AudioPlayer, DurationRange, MediaError, MediaEvent, MediaEvents, MediaFormat,
        MediaInitialization, MediaKind, MediaOptions, MediaPlayerBackend, MediaPlayerPlatform,
        MediaPlayerValue, MediaRequest, MediaSource, VideoPicture, VideoPlayer,
        VideoPlayerController, VideoProgressColors, VideoProgressIndicator,
        set_media_player_platform,
    };
}

/// Opt-in Controls convenience imports, with the base [`prelude`]. Controls stay separate from the base
/// prelude so applications without the optional `controls` feature keep the
/// renderer-neutral API surface.
#[cfg(feature = "controls")]
pub mod controls_prelude {
    pub use crate::prelude::*;
    pub use incular_controls::prelude::*;
}

/// Opt-in Material convenience imports, with the base [`prelude`]. Material is intentionally not part of
/// [`prelude`] so a base Widgets application cannot accidentally depend on a
/// design system. Enable the `material` feature and import this module when
/// using Material components.
#[cfg(feature = "material")]
pub mod material_prelude {
    pub use crate::prelude::*;
    pub use incular_material::prelude::*;
    // Material's own types win over the neutral ones of the same name.
    pub use incular_material::prelude::{
        Dialog, MenuController, RadioGroup, TextInputAction, TextInputType, TooltipTriggerMode,
    };
}

pub use incular_core::app_build_version;
#[cfg(any(
    feature = "desktop-host",
    feature = "web-host",
    feature = "mobile-host"
))]
pub use incular_platform as platform;

#[cfg(any(
    feature = "desktop-host",
    feature = "web-host",
    feature = "mobile-host"
))]
pub use incular_wgpu as wgpu;

#[cfg(all(
    feature = "desktop-host",
    not(feature = "desktop-minimal"),
    not(any(
        feature = "d3d11",
        feature = "dx12",
        feature = "metal",
        feature = "vulkan",
        feature = "gl"
    ))
))]
compile_error!(
    "`desktop-host` needs at least one GPU backend feature: d3d11, dx12, metal, vulkan or gl"
);

#[cfg(all(
    feature = "web-host",
    not(any(feature = "webgpu", feature = "webgl", feature = "web-minimal"))
))]
compile_error!("`web-host` needs a browser GPU backend feature: webgpu, webgl or web-minimal");

/// Browser entry over the shared Winit host (`wasm32` targets).
#[cfg(feature = "web-host")]
pub use incular_web as web;

#[cfg(all(feature = "desktop-host", target_os = "linux"))]
pub use incular_linux as linux;

#[cfg(all(feature = "desktop-host", target_os = "macos"))]
pub use incular_macos as macos;
#[cfg(all(feature = "desktop-host", target_os = "windows"))]
pub use incular_windows as windows;

/// `[links]` of the app's `Incular.toml`, which `cargo incular` sets for the
/// build. Other systems read it from the app's manifest.
#[cfg(all(
    feature = "desktop-host",
    any(target_os = "linux", target_os = "windows")
))]
const DECLARED_LINKS: Option<&str> = option_env!("INCULAR_LINKS");

/// The app's id and name, for its notifications; set like [`DECLARED_LINKS`].
#[cfg(all(
    feature = "desktop-host",
    any(target_os = "linux", target_os = "windows")
))]
const DECLARED_APP: Option<&str> = option_env!("INCULAR_APP");

/// `[[shortcuts]]`, which these systems get from the app itself; set like the
/// others.
#[cfg(all(
    feature = "desktop-host",
    any(target_os = "macos", target_os = "windows")
))]
const DECLARED_SHORTCUTS: Option<&str> = option_env!("INCULAR_SHORTCUTS");

/// The app's id, under which its background tasks are kept; set like the
/// others.
#[cfg(all(
    feature = "desktop-host",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
const DECLARED_ID: Option<&str> = option_env!("INCULAR_APP_ID");

/// Runs an application on the native backend selected by the compilation target.
#[cfg(all(feature = "desktop-host", target_os = "linux"))]
pub fn run(mut application: incular_runtime::Application) -> Result<(), incular_linux::RunError> {
    application.declare_links(DECLARED_LINKS.and_then(links::DeclaredLinks::parse));
    application.declare_id(DECLARED_ID);
    application.declare_app(DECLARED_APP.and_then(notifications::DeclaredApp::parse));
    incular_linux::run_application(application)
}
/// Runs the native Windows event loop on the calling main thread.
/// Returns typed backend errors.
#[cfg(all(feature = "desktop-host", target_os = "windows"))]
pub fn run(mut application: incular_runtime::Application) -> Result<(), incular_windows::RunError> {
    application.declare_links(DECLARED_LINKS.and_then(links::DeclaredLinks::parse));
    application.declare_id(DECLARED_ID);
    application.declare_app(DECLARED_APP.and_then(notifications::DeclaredApp::parse));
    application.declare_icon_shortcuts(
        DECLARED_SHORTCUTS.map_or_else(Vec::new, icon_shortcuts::Item::parse_declared),
    );
    incular_windows::run_application(application)
}
/// Runs the native macOS event loop on the calling main thread.
/// Returns typed backend errors.
#[cfg(all(feature = "desktop-host", target_os = "macos"))]
pub fn run(mut application: incular_runtime::Application) -> Result<(), incular_macos::RunError> {
    application.declare_id(DECLARED_ID);
    application.declare_icon_shortcuts(
        DECLARED_SHORTCUTS.map_or_else(Vec::new, icon_shortcuts::Item::parse_declared),
    );
    incular_macos::run_application(application)
}

/// Starts the application in a canvas appended to the page. The page owns the
/// event loop, so this returns as soon as the host is installed.
#[cfg(all(feature = "web-host", target_arch = "wasm32"))]
pub fn run(application: incular_runtime::Application) -> Result<(), incular_web::RunError> {
    incular_web::run_application(application)
}

/// Android embedder entry: the activity runs the app's `main`, whose
/// [`run`] call hands the application to the activity.
#[cfg(all(feature = "mobile-host", target_os = "android"))]
pub use incular_android as android;

/// iOS embedder entry over UIKit.
#[cfg(all(feature = "mobile-host", target_os = "ios"))]
pub use incular_ios as ios;

/// Hands the application to the Android activity, which drives it. Returns
/// immediately; the activity owns the event loop.
#[cfg(all(feature = "mobile-host", target_os = "android"))]
pub fn run(application: incular_runtime::Application) -> Result<(), incular_android::RunError> {
    incular_android::run_application(application)
}

/// Runs the UIKit application on the calling main thread. Never returns on
/// success; UIKit owns the process.
#[cfg(all(feature = "mobile-host", target_os = "ios"))]
pub fn run(application: incular_runtime::Application) -> Result<(), incular_ios::RunError> {
    incular_ios::run_application(application)
}

/// Formats a snapshot into standard overlay lines (thin wrapper over
/// [`incular_runtime::PerformanceSnapshot::overlay_lines`]).
#[must_use]
pub fn overlay_lines(snapshot: &runtime::PerformanceSnapshot) -> Vec<String> {
    snapshot.overlay_lines()
}
