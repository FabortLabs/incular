//! Declarative widgets and the retained element/render tree.
//!
//! The public crate root provides canonical first-class Flutter-style widget descriptors
//! while internal retained tree execution remains Rust-native.
//!
//! Author UI with concrete widget types and erase to [`Widget`] only at composition or
//! framework boundaries:
//!
//! ```
//! use incular_widgets::{Column, Padding, Text, Widget};
//!
//! let screen: Widget = Padding::all(
//!     16.0,
//!     Column::new([
//!         Widget::from(Text::new("Title")),
//!         Widget::from(Text::new("Body")),
//!     ]),
//! )
//! .into();
//!
//! assert_eq!(screen.debug_type_name(), "Padding");
//! ```
//!
//! `Widget` is intentionally an opaque transport value. Application-specific widgets should
//! normally be ordinary Rust components/functions that compose these public descriptors.
//! Custom drawing uses [`CustomPaint`] / [`CustomPainter`]. The retained built-in taxonomy is
//! sealed; Incular does not expose `WidgetKind` or a public trait-object render protocol.

mod macros;
mod property;
pub use property::Property;

mod advanced_scrolling;
mod advanced_slivers;
mod animated_cross_fade;
mod animated_size;
mod animated_switcher;
mod animation_transitions;
mod app_shell;
mod asset_bundle;
mod async_builders;
mod back_gesture;
mod box_fit;
mod clipboard_status;
mod compositing;
mod content_insertion;
mod context_menu;
mod copy_scope;
mod custom_layout;
#[cfg(feature = "devtools")]
#[doc(hidden)]
pub mod devtools;
#[cfg(feature = "devtools")]
mod devtools_automation;
#[cfg(feature = "devtools")]
pub(crate) mod devtools_edit;
#[cfg(feature = "devtools")]
pub(crate) mod devtools_props;
#[cfg(feature = "devtools")]
mod devtools_trees;
mod dismissible;
mod display_feature_sub_screen;
mod drag_boundary;
mod drag_drop;
mod dx;
mod editable_paint;
mod environment;
mod expansible;
mod explicit_animations;
pub mod extensions;
mod glyph_icon;
mod icon_theme;
mod render_box;
mod selection_overlay;
mod slotted_layout;
mod stateful_builder;
mod status_transition;
mod svg;
mod system_context_menu;
mod text_selection_gestures;
mod text_selection_handles;
pub use dx::compose::{WidgetListItem, local};
pub use dx::motion;
pub use dx::transition::{TransitionExt, Transitionable};
mod external_drop;
mod fade_in_image;
mod field_binding;
mod flutter_logo;
mod flutter_logo_decoration;
mod focus_keyboard;
mod forms;
mod gestures;
mod hero;
mod implicit_animations;
mod indexed_semantics;
mod inherited_data;
mod inspector_deep_link;
mod inspector_objects;
mod inspector_project_roots;
mod inspector_scope;
mod keep;
mod uri_escapes;
pub use inspector_deep_link::{
    DevToolsDeepLinkProperty, active_dev_tools_server_address, connected_service_uri,
    dev_tools_inspector_uri, set_active_dev_tools_server_address, set_connected_service_uri,
};
pub use inspector_objects::{
    FlutterInspectorObjectError, FlutterInspectorObjectId, FlutterInspectorObjects,
};
pub use inspector_project_roots::FlutterInspectorProjectRoots;
pub use inspector_scope::{DisableWidgetInspectorScope, EnableWidgetInspectorScope};
mod canvas_text;
mod feedback;
mod interactive_viewer;
#[doc(hidden)]
pub mod internal;
mod layout;
mod magnifier;
mod navigation;
mod navigation_scopes;
mod notification;
mod overscroll_indicator;
pub use canvas_text::CanvasTextExt;

mod painting_effects;
mod platform_view;
mod platform_widgets;
mod precache_image;
mod provider_image;
mod radio_selection;
mod raw_input;
mod raw_menu_anchor;
mod raw_tooltip;
mod recursion;
mod render_object;
mod repeating_animation_builder;
mod safe_area;
mod scroll_aware_image_provider;
mod scroll_behavior;
mod scrolling;
mod selection;
mod selection_container;
mod selection_listener;
mod selection_surface;
mod semantic_child_configurations;
mod semantics;
mod semantics_announcement_host;
mod semantics_debugger;
mod shortcut_registry;
#[cfg(debug_assertions)]
mod shortcut_scope_diagnostics;
mod size_changed;
mod spell_check;
mod text_formatters;
mod texture;
mod toggleable;
mod transient;
mod tree;
mod tweens;
mod undo_history;
mod undo_history_controller;
mod util;
pub use toggleable::{
    DEFAULT_TOGGLE_REACTION_DURATION, Toggleable, ToggleablePainter, ToggleableRadialReaction,
    ToggleableState,
};
mod audio;
mod deferred_localizations;
mod media;
mod unique_widget;
mod utilities;
mod video;
pub mod widget_previews;
mod widget_state;
pub use deferred_localizations::{DeferredLocalizations, LocalizationCatalogFuture};
mod localizations_resolver;
pub use localizations_resolver::LocalizationsResolver;
mod widgets_localizations;
pub use audio::AudioPlayer;
pub use media::{
    DurationRange, MediaError, MediaEvent, MediaEvents, MediaFormat, MediaInitialization,
    MediaKind, MediaOptions, MediaPlayerBackend, MediaPlayerPlatform, MediaPlayerValue,
    MediaRequest, MediaSource, VideoPicture, set_media_player_platform,
};
pub use undo_history::{UndoHistory, UndoHistoryOptions};
pub use undo_history_controller::{UndoHistoryController, UndoHistoryValue};
pub use video::{VideoPlayer, VideoPlayerController, VideoProgressColors, VideoProgressIndicator};
pub use widget_state::{
    WidgetState, WidgetStateBorderSide, WidgetStateColor, WidgetStateDiagnostic, WidgetStateMapper,
    WidgetStateMouseCursor, WidgetStateOutlinedBorder, WidgetStateProperty, WidgetStatePropertyAll,
    WidgetStateTextStyle, WidgetStates, WidgetStatesConstraint, WidgetStatesController,
};
pub use widgets_localizations::{DefaultWidgetsLocalizations, WidgetsLocalizations};

// Re-export only the Flutter Widgets vocabulary.  Retained-tree IDs,
// renderer diagnostics, and Incular-only helpers stay private to this crate;
// the facade's `internal` module is the sole explicitly documented bridge for
// sibling implementation crates.
pub use advanced_scrolling::{
    CacheExtentStyle, ChangeReportingBehavior, ChildVicinity, DiagonalDragBehavior,
    DraggableAnimationStep, DraggableControllerInUse, DraggableExtentError,
    DraggableNotificationSubscription, DraggableScrollableActuator, DraggableScrollableController,
    DraggableScrollableNotification, DraggableScrollableSheet, DraggableScrollableState,
    DraggableSheetDelta, DraggableSheetExtent, DraggableSizeAnimation, DraggableSnap,
    DraggableSnapError, DraggableSnapTarget, FixedExtentScrollController, InvalidChildVicinity,
    ListWheelScrollView, ListWheelViewport, RawScrollbar, RawScrollbarGeometry,
    RawScrollbarOrientation, RawScrollbarStyle, ScrollbarCursorState, ScrollbarPaintError,
    ScrollbarPainter, ScrollbarPainterStyle, SignedWheelLayout, SignedWheelViewport,
    TwoDimensionalCellData, TwoDimensionalCellParentData, TwoDimensionalChildDelegate,
    TwoDimensionalChildLayout, TwoDimensionalConfigError, TwoDimensionalConstraints,
    TwoDimensionalScrollDelta, TwoDimensionalScrollView, TwoDimensionalScrollable,
    TwoDimensionalScrollableState, TwoDimensionalViewport, TwoDimensionalViewportLayout,
    TwoDimensionalViewportParentData, WheelChildDelegate, WheelChildLayout, WheelConfigError,
    WheelLayout, WheelMatrix, WheelProjection,
};
pub use advanced_slivers::{
    AnimatedGrid, AnimatedGridController, AnimatedItem, AnimatedItemBuilder, AnimatedItemPhase,
    AnimatedList, AnimatedListController, AnimatedRemovedItemBuilder, AutomaticKeepAlive,
    AutomaticKeepAliveClient, AutomaticKeepAliveClientController, KeepAlive, KeepAliveHandle,
    KeepAliveNotification, KeepAliveRegistry, SliverAnimatedGrid, SliverAnimatedGridController,
    TreeRowAnimation, TreeSliver, TreeSliverController, TreeSliverIndentation, TreeSliverNode,
    TreeSliverNodeId,
};
pub use animated_cross_fade::{AnimatedCrossFade, AnimatedCrossFadeBuilder, CrossFadeState};
pub use animated_size::{AnimatedSize, AnimatedSizePhase, AnimatedSizeStatus};
pub use animated_switcher::{
    AnimatedSwitcher, AnimatedSwitcherAnimatedTransitionBuilder, AnimatedSwitcherLayoutBuilder,
    AnimatedSwitcherTransitionBuilder,
};
pub use animation_transitions::{
    AlignTransition, AnimatedTransitionBuilder, DecoratedBoxTransition, Decoration,
    DefaultTextStyleTransition, DualTransitionBuilder, MatrixTransition, PositionedTransition,
    RelativePositionedTransition, RelativeRect, RelativeRectTween, SizeTransition, TweenAnimation,
};
pub use app_shell::{
    ApplicationBootstrapHost, ApplicationBootstrapOptions, ApplicationBootstrapSpec,
    AuxiliaryViewError, AuxiliaryViewHandle, AuxiliaryViewHost, AuxiliaryViewOutcome,
    AuxiliaryViewRequest, BackButtonDispatcher, BackCallbackSubscription, BasicRouterDelegate,
    ChildBackButtonDispatcher, ClosureRouteInformationParser, HostRouteInformationProvider,
    InitialRouteWarning, MemoryRouteInformationProvider, MissingApplicationTitle,
    NavigationNotification, NavigationNotificationKind, NavigationNotificationListener,
    NavigationNotificationSubscription, NoopAuxiliaryViewHost, NoopWindowChromeSink,
    PlatformRouteInformationProvider, RootBackButtonDispatcher, RouteHistoryTask, RouteInformation,
    RouteInformationListener, RouteInformationParser, RouteInformationProvider,
    RouteInformationReportingType, RouteInformationSubscription, RouteWork, Router, RouterConfig,
    RouterData, RouterDelegate, RouterDelegateListener, RouterDelegateSubscription, RouterError,
    RouterHistory, StringRouteInformationParser, Title, TitleController, TitleData, TitleError,
    View, ViewAnchor, ViewAnchorController, ViewAnchorData, ViewAnchorSubscription, ViewCollection,
    ViewController, ViewData, ViewEvent, ViewId, ViewLifecycle, ViewMetrics, ViewSubscription,
    WidgetsApp, WidgetsAppController, WidgetsAppData, WidgetsAppRouterOptions, WindowChromeSink,
    WindowController, WindowDelegate, WindowDragRegion, WindowHost, WindowOpenError,
    WindowPositioner, WindowPositionerAnchor, WindowPositionerConstraintAdjustment, WindowRegistry,
    WindowResizeRegion, WindowScope, WindowScopeData, normalize_route_location,
};
pub use asset_bundle::DefaultAssetBundle;
pub use async_builders::{
    AsyncSnapshot, AsyncSnapshotDataError, AsyncWidgetBuilder, ConnectionState, FutureBuilder,
    StreamAlreadyListened, StreamBuilder, StreamBuilderBase, StreamEvent, UiCompleter, UiFuture,
    UiStream, UiStreamController, UiStreamSubscription,
};
pub use back_gesture::{
    BackGestureDispatch, BackGestureNotification, BackGestureObserver, BackGestureObserverFailure,
    BackGestureObserverRegistration, add_back_gesture_observer, add_shared_back_gesture_observer,
    dispatch_back_gesture, dispatch_back_gesture_checked, dispatch_pop_route,
    dispatch_pop_route_checked,
};
pub use box_fit::{FittedSizes, apply_box_fit};
pub use clipboard_status::{ClipboardStatus, ClipboardStatusNotifier, ClipboardStatusTask};
pub use compositing::{
    AnnotatedRegion, BackdropFilter, BackdropGroup, CompositedTransformFollower,
    CompositedTransformTarget, ShaderCallback, ShaderMask,
};
#[doc(hidden)]
pub use content_insertion::{
    ContentInsertionConfiguration, DEFAULT_CONTENT_INSERTION_MIME_TYPES,
    EmptyContentInsertionMimeTypes,
};
pub use context_menu::TextContextMenuState;
pub use context_menu::{
    ContextMenuButtonItem, ContextMenuButtonItemUpdate, ContextMenuButtonKind,
    ContextMenuButtonType, ContextMenuController, DesktopTextSelectionToolbarLayoutDelegate,
    EditableTextContextMenuBuilder, TextContextMenu, TextSelectionToolbarAnchors,
    TextSelectionToolbarLayoutDelegate,
};
pub use copy_scope::CopyScope;
pub use custom_layout::{
    CustomMultiChildLayout, CustomSingleChildLayout, Flow, FlowDelegate, FlowPaintError,
    FlowPaintingContext, IgnoreBaseline, LayoutChildError, LayoutChildId, LayoutId, LayoutRelayout,
    MissingLayoutChild, MultiChildLayoutContext, MultiChildLayoutDelegate, PositionedDirectional,
    SingleChildLayoutDelegate,
};
pub use dismissible::{DismissDirection, DismissUpdateDetails, Dismissible};
pub use display_feature_sub_screen::DisplayFeatureSubScreen;
pub use drag_boundary::{DragBoundary, DragBoundaryDelegate, RectDragBoundary};
pub use drag_drop::{
    DragAnchorStrategy, DragDropContext, DragTarget, DragTargetDetails, DragTargetMove, Draggable,
    DraggableDetails, LongPressDraggable,
};
#[doc(hidden)]
pub use drag_drop::{DragFeedbackEntry, DragFeedbackHost};
pub use editable_paint::{
    EditableTextPaintContext, EditableTextPainter, EditableTextPainterDelegate,
};
pub use environment::{
    ContentSensitivity, DefaultSelectionStyle, DefaultTextHeightBehavior, DefaultTextParagraph,
    DefaultTextStyle, DeviceOrientationBuilder, Directionality, DisplayCornerRadii,
    InheritedProvider, Localizations, LookupBoundary, MediaQuery, MediaQueryData, MediaQueryEdges,
    Orientation, OrientationBuilder, PrimaryScrollController, ScrollConfiguration,
    SensitiveContent, SensitiveContentHost, TickerMode, TickerModeData, TickerModeEnabledNotifier,
    TickerModeValuesNotifier,
};
pub use expansible::{Expansible, ExpansibleController};
pub use explicit_animations::{
    AnimatedBuilder, Listenable, ListenableBuilder, TransitionBuilder, ValueListenable,
    ValueListenableBuilder,
};
pub use fade_in_image::{FadeInImage, FadeInImageTransition};
pub use feedback::Feedback;
pub use field_binding::{FieldBinding, TextFieldBinding};
pub use flutter_logo::{FlutterLogo, FlutterLogoLayout, FlutterLogoStyle};
pub use flutter_logo_decoration::FlutterLogoDecoration;
#[doc(hidden)]
pub use focus_keyboard::RuntimeKeyIntent;
pub use focus_keyboard::{
    Action, ActionContext, ActionDispatchInvocation, ActionDispatcher, ActionInvocationPhase,
    ActionListener, ActionLookupError, ActionOutput, ActionOverrideIntentError,
    ActionOverrideInvocation, ActionResult, ActionScope, Actions, ActivateIntent,
    ButtonActivateIntent, CallbackAction, CallbackShortcuts, Command, CommandId,
    CopySelectionTextIntent, CustomFocusTraversalPolicy, DeleteCharacterIntent,
    DeleteToNextWordBoundaryIntent, DirectionalFocusIntent, DoNothingAction,
    DoNothingAndStopPropagationIntent, DoNothingIntent, ExcludeFocus, ExcludeFocusTraversal,
    ExpandSelectionToDocumentBoundaryIntent, ExtendSelectionByCharacterIntent,
    ExtendSelectionToDocumentBoundaryIntent, ExtendSelectionToLineBreakIntent,
    ExtendSelectionToNextParagraphBoundaryIntent, ExtendSelectionToNextWordBoundaryIntent,
    ExtendSelectionVerticallyToAdjacentLineIntent, ExtendSelectionVerticallyToAdjacentPageIntent,
    Focus, FocusManager, FocusNode, FocusOrder, FocusScope, FocusScopeNode, FocusScopeSubscription,
    FocusTraversalCandidate, FocusTraversalGroup, FocusTraversalOrder, FocusTraversalPolicy,
    FocusTraversalPolicyData, FocusTraversalPolicyKind, FocusTraversalRequest,
    FocusableActionDetector, Intent, KeyEventResult, KeyboardListener, LockState, LogicalKeySet,
    LogicalShortcutKey, NextFocusAction, NextFocusIntent, OrderedTraversalPolicy, PasteTextIntent,
    PreviousFocusAction, PreviousFocusIntent, RawKeyboardListener, RawKeyboardListenerError,
    ReadingOrderTraversalPolicy, RedoTextIntent, RequestFocusAction, RequestFocusIntent,
    ScopedActionDispatcher, SelectAllTextIntent, SequentialFocusHost, ShortcutActivator,
    ShortcutKey, ShortcutManager, ShortcutScope, ShortcutTrigger, Shortcuts, SingleActivator,
    UndoTextIntent, UnfocusDisposition, VoidCallbackAction, VoidCallbackIntent,
    WidgetOrderTraversalPolicy,
};
pub use forms::{
    AutocompleteAsyncOptionsBuilder, AutocompleteFieldViewBuilder, AutocompleteHighlightedOption,
    AutocompleteOnSelected, AutocompleteOptionsBuilder, AutocompleteOptionsViewBuilder,
    AutocompleteSubmitController, AutofillGroup, AutovalidateMode, CallbackTextInputFormatter,
    FilteringTextInputFormatter, Form, FormController, FormField, FormFieldState, FormState,
    GenericFormField, LengthLimitingTextInputFormatter, MaxLengthEnforcement,
    OptionsViewOpenDirection, RawAutocomplete, RegisteredFormField, TextInputFormatter,
};
pub use gestures::{
    AbsorbPointer, DragDownDetails, DragEndDetails, DragStartDetails, DragUpdateDetails,
    ForcePressDetails, GestureDetector, HitTestBehavior, IgnorePointer, TapUpDetails,
};
pub use glyph_icon::{GlyphIcon, UnsupportedGlyphBlendMode};
pub use hero::{
    CreateRectTween, Hero, HeroAnimatedShuttleBuilder, HeroAnimatedShuttleContext,
    HeroFlightDirection, HeroFlightShuttleBuilder, HeroMode, HeroPlaceholderBuilder, HeroRectTween,
    HeroShuttleContext, HeroTag,
};
pub use icon_theme::{IconTheme, IconThemeBuilder, IconThemeData};
pub use implicit_animations::{
    AlignmentGeometry, AnimatedAlign, AnimatedContainer, AnimatedDefaultTextStyle,
    AnimatedFractionallySizedBox, AnimatedOpacity, AnimatedPadding, AnimatedPhysicalModel,
    AnimatedPositioned, AnimatedPositionedDirectional, AnimatedRotation, AnimatedScale,
    AnimatedSlide, EdgeInsetsGeometry, TweenAnimationBuilder, TweenAnimationWidgetBuilder,
};
pub use incular_animation::{
    Animatable, AnimatableExt, Animation, AnimationController, AnimationSource, AnimationStatus,
    AnimationStyle, CompoundAnimation, Curve, CurveTween, CurvedAnimation, Curves, DoubleAnimation,
    DrivenAnimation, LinearTween, ProxyAnimation, ReverseAnimation, Simulation, Ticker,
    TickerFuture, TrainHoppingAnimation, Tween, always_complete, always_dismissed,
    disable_animations,
};
pub use incular_config::{
    Alignment, AlignmentDirectional, Axis, AxisDirection, Brightness, Clip, CrossAxisAlignment,
    FlexFit, FractionalOffset, MainAxisAlignment, MainAxisSize, StackFit, TextDirection,
    TransientPresentation, TransientRole, VerticalDirection, ViewConfiguration,
    ViewConfigurationError, WrapAlignment, WrapCrossAlignment,
};
pub use incular_core::{Color, Key, LocalKey, ObjectKey, Offset, Rect, Size, UniqueKey, ValueKey};
pub use incular_gestures::PrioritizedIntents;
#[doc(hidden)]
pub use incular_gestures::RawKeyDelivery;
pub use incular_gestures::{
    AndroidRawKeyData, AppleKeyPlatform, AppleRawKeyData, FocusExtent, FocusKeyEventHandler,
    FocusRawKeyEventHandler, FocusRect, FuchsiaRawKeyData, LinuxKeyToolkit, LinuxRawKeyData,
    RawKeyEvent, RawKeyPlatformData, RawKeyboardModifier, RawKeyboardSide, TapCallbackError,
    TapCallbackErrorHandler, TapCallbackKind, TapCancelReason, TraversalDirection,
    TraversalEdgeBehavior, WebRawKeyData, WindowsRawKeyData, set_tap_callback_error_handler,
};
pub use incular_gestures::{
    ArenaGestureRecognizer, EagerGestureRecognizer, HorizontalDragGestureRecognizer,
    LongPressGestureRecognizer, PanGestureRecognizer, TapGestureRecognizer,
    VerticalDragGestureRecognizer,
};
pub use incular_gestures::{FocusHighlightManager, FocusHighlightMode, FocusHighlightStrategy};
pub use incular_image::{
    AnyImageProvider, AssetBundleImageKey, AssetImage, ExactAssetImage, FileImage,
    ImageAssetBundle, ImageChunkEvent, ImageConfiguration, ImageLoadState, ImageProvider,
    ImageResizeOptions, ImageStream, ImageStreamCompleter, MemoryImage, ResizeImage,
    ResizeImageKey, ResizeImagePolicy,
};
pub use incular_image::{
    NetworkImage, NetworkImageLoader, NetworkImageOptions, NetworkImageRequest,
};
#[cfg(not(target_arch = "wasm32"))]
pub use incular_image::{NetworkImageHttpClient, NetworkImageJob, NetworkImageResponse};
pub use incular_layout::position_dependent_box;
pub use incular_platform::autofill::AutofillContextAction;
pub use incular_platform::{
    BackGestureEvent, DefaultSpellCheckService, PlatformViewCommand, PlatformViewCompositing,
    PlatformViewId, PlatformViewPointerEvent, PredictiveBackEvent, SmartDashesType,
    SmartQuotesType, SpellCheckCallback, SpellCheckResultCallback, SpellCheckResults,
    SpellCheckService, SpellCheckWordAction, SpellCheckWordCallback, SuggestionSpan, SwipeEdge,
    SystemUiOverlayStyle,
};
pub use incular_platform::{SystemSound, SystemSoundType};
pub use incular_rendering::{
    Annotation, BlendMode, Canvas, ColorFilter, FilterQuality, LayerAnchor, LayerLink,
    LinearGradient, Paint, PaintStyle, Path, RRect, RadialGradient, Shader, Shadow, SweepGradient,
};
pub use incular_rendering::{SelectionResult, SelectionUtils};
pub use incular_scroll::{
    ClampingScrollPhysics, FixedExtentSliverMetrics, ItemPosition, ItemScrollController,
    ItemTarget, PageMetrics, PageMetricsUpdate, ScrollAnimation, ScrollAnimationCompletion,
    ScrollController, ScrollControllerError, ScrollDragDetails, ScrollDriveMove, ScrollDriveSample,
    ScrollMetrics, ScrollMetricsNotification, ScrollNotification, ScrollNotificationContext,
    ScrollNotificationSubscription, ScrollNotificationType, ScrollPhysics,
    ScrollViewKeyboardDismissBehavior, SliverConstraints, SliverGrowthDirection,
    SliverLayoutDimensions, SliverUserScrollDirection, TrackingScrollController, ViewportOffset,
};
pub use incular_semantics::{
    AccessibilityFocusBlockType, SemanticValidationResult, SemanticsInputType,
};
pub use incular_svg::{SkippedFeature, SvgColors, SvgError, SvgFeature, SvgPicture};
pub use incular_text::{
    BoxHeightStyle, BoxWidthStyle, FontFeature, FontVariation, FontWeight, Hyphens, IconData,
    IconDataProperty, RichText, StrutStyle, TextAlign, TextBaseline, TextEditingController,
    TextEditingValue, TextHeightBehavior, TextMetricAdjustment, TextOverflow, TextRange,
    TextScaler, TextSelection, TextSpan, TextSpanGesture, TextSpanGestureKind, TextStyle,
    TextStyleApply, TextWidthBasis, WidgetSpan, lerp_font_variations,
};
pub use incular_text::{FlutterTextEditingValue, FlutterTextSelection};
pub use indexed_semantics::IndexedSemantics;
pub use inherited_data::{
    CapturedThemes, InheritedModel, InheritedModelData, InheritedNotifier, InheritedTheme,
    SharedAppData, SharedAppDataKey, SharedAppDataStore,
};
pub use interactive_viewer::{
    InteractiveViewer, InteractiveViewerViewport, PanAxis, TransformationController,
};
pub use keep::Keep;
pub use layout::{
    Align, AspectRatio, Baseline, BoxColor, Builder, Center, ClipDelegate, ClipOval, ClipPath,
    ClipRRect, ClipReclip, ClipRect, ClipShape, ColoredBox, Column, ConstrainedBox,
    ConstraintsTransformBox, ConstraintsTransformPreset, Container, CustomClipper, CustomPaint,
    CustomPaintCacheHintError, Expanded, FittedBox, Flex, Flexible, FractionalTranslation,
    FractionallySizedBox, IndexedStack, IntrinsicHeight, IntrinsicWidth, KeyedSubtree,
    LayoutBuilder, LimitedBox, MaxIntrinsicSize, NavigationToolbar, Offstage, OverflowBar,
    OverflowBarAlignment, OverflowBox, OverflowBoxFit, Padding, Placeholder, Positioned,
    PreferredSize, RepaintBoundary, RotatedBox, Row, SizedBox, SizedOverflowBox, Spacer,
    SparseTableError, Stack, Table, TableCell, TableCellVerticalAlignment, TableColumnWidth,
    TableRow, TableRowLengthError, UnconstrainedBox, Visibility, Wrap,
};
pub use magnifier::{
    MagnifierBuilder, MagnifierController, MagnifierDecoration, MagnifierInfo, MagnifierScaleError,
    RawMagnifier, TextMagnifierConfiguration,
};
/// The navigation-scope dispatcher is kept under an explicit name so a future
/// app-shell `BackButtonDispatcher` can coexist in this facade without a
/// duplicate public binding.
pub use navigation::BackButtonDispatcher as NavigationBackButtonDispatcher;
pub use navigation::{
    AnimatedModalBarrier, BackButtonListener, BackDispatchReport, BackHandlerResult,
    BackRegistration, ModalBarrier, NavigatorPopHandler, NavigatorPopHandlerController,
    OptionalColorAnimation, PageStorage, PageStorageBucket, PageStorageIdentifier, PageStorageKey,
    PopAttempt, PopScope, PopScopeController, RestorationScopeUnavailable, RootRestorationScope,
    RootRestorationState, UnmanagedRestorationScope, WillPopScope, current_page_storage_bucket,
    current_restoration_scope, require_restoration_scope,
};
pub use navigation_scopes::{OverlayHost, OverlayPortal, OverlayPortalController};
pub use notification::{LayoutChangedNotification, Notification, NotificationDispatcher};
pub use overscroll_indicator::{
    GlowingOverscrollIndicator, OverscrollIndicatorNotification, StretchEffect,
    StretchingOverscrollIndicator,
};
pub use painting_effects::{
    AlignedShapeGradient, AutomaticNotchedShape, BeveledRectangleBorder, BlurStyle, Border,
    BorderComposition, BorderDirectional, BorderRadius, BorderRadiusDirectional,
    BorderRadiusGeometry, BorderRadiusResolutionError, BorderSide, BorderStyle, BoxBorder,
    BoxBorderLayer, BoxBorderOutline, BoxBorderStack, BoxBorderValue, BoxDecoration,
    BoxLinearGradient, BoxRadialGradient, BoxShadow, BoxShape, BoxSweepGradient, CircleBorder,
    CircularNotchedRectangle, ClipRSuperellipse, CompoundBorder, ContinuousRectangleBorder,
    CustomBoxBorder, CustomBoxBorderHandle, CustomPainter, CustomPainterSemantics,
    DecoratedShapeBox, DecorationImage, DecorationImageErrorHandler, DecorationImageSource,
    DecorationPosition, EllipticalRoundedRect, GridPaper, ImageFiltered, ImageIcon, LinearBorder,
    LinearBorderEdge, NotchedShape, OutlinedBorder, OutlinedBorderLerpError, OvalBorder,
    PhysicalModel, PhysicalShape, PhysicalShapeClipper, Radius, RawImage, RoundedCircleOutline,
    RoundedRectangleBorder, RoundedSuperellipseBorder, SemanticsBuilder, ShapeBorder,
    ShapeBorderClipper, ShapeDecoration, SnapshotController, SnapshotMode, SnapshotPainter,
    SnapshotPainterHandle, SnapshotWidget, StadiumBorder, StarBorder, StarBorderError,
    StarBorderUpdate, TableBorder, TileMode, lerp_outlined_border, lerp_shape_border,
};
pub use platform_view::{
    AndroidView, AppKitView, PlatformViewController, PlatformViewCreationParams,
    PlatformViewHitTestBehavior, PlatformViewIdClaimError, PlatformViewLink, PlatformViewPlacement,
    PlatformViewSurface, UiKitView,
};
pub use platform_widgets::{
    MenuDispatchResult, MenuItemId, MenuOwnerId, NoopPlatformMenuDelegate, PlatformMenu,
    PlatformMenuBar, PlatformMenuBarController, PlatformMenuBuildError, PlatformMenuDelegate,
    PlatformMenuEntry, PlatformMenuEvent, PlatformMenuItem, PlatformMenuItemGroup,
    PlatformMenuShortcut, PlatformMenuSnapshot, PlatformMenuSnapshotNode, PlatformMenuUpdate,
    PlatformProvidedMenuItemType, ShortcutModifiers, ShortcutSerialization,
};
pub use precache_image::precache_image;
pub use provider_image::{
    ImageErrorBuilder, ImageFrameBuilder, ImageLoadingBuilder, ProviderImage,
};
pub use radio_selection::{
    RadioClient, RadioGroup, RadioGroupRegistry, RawRadio, RawRadioState, SelectableRegion,
};
pub use raw_input::{
    EditableTextTapOutsideIntent, EditableTextTapUpOutsideIntent, ErasedGestureRecognizerFactory,
    GestureRecognizer, GestureRecognizerFactory, GestureRecognizerFactoryError,
    GestureRecognizerFactoryWithHandlers, Listener, ListenerCallbacks, MetaData, MouseCursor,
    MouseRegion, MouseRegionCallbacks, MouseRegionDiagnostics, MouseTrackerAnnotation,
    PointerDeviceKind, PointerListenerDiagnostics, PointerPanZoomDetails, PointerSignalResolver,
    RawGestureDetector, RawGestureDetectorDiagnostics, RawPointerEvent, RoutedPointerEvent,
    SemanticsGestureDelegate, TapRegion, TapRegionCallbacks, TapRegionGroupId, TapRegionSurface,
    TextFieldTapRegion,
};
pub use raw_menu_anchor::{
    DismissIntent, DismissMenuAction, MenuCloseRequested, MenuController, MenuControllerClose,
    MenuControllerDelegate, MenuControllerOpen, MenuOpenRequested, RawMenuAnchor,
    RawMenuAnchorChildBuilder, RawMenuAnchorGroup, RawMenuAnchorOverlayBuilder, RawMenuOverlayInfo,
};
pub use raw_tooltip::{
    RawTooltip, RawTooltipBuilder, RawTooltipController, RawTooltipDurations,
    RawTooltipTriggerMode, RawTooltipVisibility, TooltipAnimationBuilder, TooltipComponentBuilder,
    TooltipDurations, TooltipPositionContext, TooltipPositionDelegate, TooltipTriggerMode,
    TooltipVisibility,
};
pub use render_box::{
    DryLayoutUnavailable, LeafRenderObjectWidget, MultiChildRenderObjectWidget, RenderBox,
    RenderBoxChildError, RenderBoxChildren, RenderBoxDryChildren, RenderBoxLayout,
    RenderObjectUpdate, RenderObjectWidget, SingleChildRenderObjectWidget,
};
pub use repeating_animation_builder::{
    RepeatMode, RepeatingAnimationBuilder, RepeatingAnimationWidgetBuilder,
};
pub use safe_area::{RemovePadding, SafeArea};
pub use scroll_aware_image_provider::{
    ScrollAwareContext, ScrollAwareImageProvider, ScrollableState,
};
pub use scroll_behavior::{
    AndroidOverscrollIndicator, MultitouchDragStrategy, ScrollAxisModifier, ScrollBehavior,
    ScrollableDetails, ScrollableDetailsUpdate, TOUCH_LIKE_DEVICE_KINDS,
};
#[doc(hidden)]
pub use scrolling::SliverKeepAliveSource;
pub use scrolling::SliverPaddingExtents;
pub use scrolling::{ClipOverlapBehavior, SliverClipRRect, SliverClipRect};
pub use scrolling::{
    CustomScrollView, DecoratedSliver, EdgeDragScrollError, EdgeDragViewport,
    EdgeDraggingAutoScroller, EnsureVisible, FloatingHeaderSnapMode, GridView, IndexedSliver,
    KeyedSliver, ListBody, ListView, NestedScrollView, NotificationListener,
    OverScrollHeaderStretchConfiguration, PageController, PageControllerError, PageReadError,
    PageView, PersistentHeaderBuilder, PersistentHeaderLayoutSettings,
    PersistentHeaderShowOnScreenConfiguration, PinnedHeaderSliver, ReorderItemProxyDecorator,
    ReorderableDelayedDragStartListener, ReorderableDragStartListener, ReorderableList,
    RevealedOffset, ScrollCacheExtent, ScrollIncrementCalculator, ScrollIncrementDetails,
    ScrollIncrementType, ScrollIntent, ScrollItemBuilderResult, ScrollNotificationObserver,
    ScrollNotificationObserverState, ScrollPositionAlignmentPolicy, Scrollable,
    SemanticIndexCallback, ShowOnScreen, ShrinkWrappingViewport, SingleChildScrollView, Sliver,
    SliverAnimatedList, SliverAnimatedListController, SliverAnimatedOpacity,
    SliverBoxPaintConfiguration, SliverBoxPainter, SliverBoxPainterFactory,
    SliverChildBuilderDelegate, SliverChildDelegate, SliverChildListDelegate,
    SliverConstrainedCrossAxis, SliverCrossAxisExpanded, SliverCrossAxisGroup,
    SliverEnsureSemantics, SliverFadeTransition, SliverFillRemaining, SliverFillViewport,
    SliverFixedExtentList, SliverFloatingHeader, SliverGrid, SliverGridDelegate,
    SliverGridGeometry, SliverGridLayout, SliverGridRegularTileLayout,
    SliverHeaderOverscrollBehavior, SliverHeaderScrollBehavior, SliverIgnorePointer, SliverLayout,
    SliverLayoutBuilder, SliverList, SliverMainAxisGroup, SliverMultiBoxAdaptorParentData,
    SliverNaturalHeader, SliverOffstage, SliverOpacity, SliverOverlapAbsorber, SliverOverlapHandle,
    SliverOverlapInjector, SliverPadding, SliverPaintOrder, SliverPersistentHeader,
    SliverPrototypeExtentList, SliverReorderController, SliverReorderableList,
    SliverResizingHeader, SliverSafeArea, SliverSemantics, SliverToBoxAdapter,
    SliverVariedExtentList, SliverVisibility, SliverVisibilityFlagError, Viewport,
};
pub use selection::{
    SelectableChildPolicy, SelectableRegionSelectionStatus,
    SelectableRegionSelectionStatusNotifier, SelectableRegionSelectionStatusScope, SelectedContent,
    SelectedContentRange, SelectionAreaController, SelectionContainerDelegate, SelectionDetails,
    SelectionEvent, SelectionExtendDirection, SelectionGeometry, SelectionHandleType,
    SelectionListenerNotifier, SelectionPoint, SelectionStatus, TextGranularity,
    TextSelectionPoint,
};
pub use selection_container::{SelectionContainer, SelectionRegistrar, SelectionRegistrarScope};
pub use selection_listener::SelectionListener;
pub use selection_overlay::{
    SelectionOverlay, SelectionOverlayControls, SelectionOverlayDrag, SelectionOverlayEndpoint,
};
pub use selection_surface::{Selectable, SelectableSurface};
pub use semantic_child_configurations::ChildSemanticsConfigurationsDelegate;
pub use semantics::{BlockSemantics, ExcludeSemantics, MergeSemantics, Semantics};
pub use semantics_announcement_host::{
    SemanticsAnnouncementError, SemanticsAnnouncementHost, SemanticsAnnouncer,
};
pub use semantics_debugger::{DEFAULT_SEMANTICS_DEBUGGER_NODE_LIMIT, SemanticsDebugger};
pub use shortcut_registry::{
    CharacterActivator, RegistryActivator, ShortcutBinding, ShortcutRegistrar, ShortcutRegistry,
    ShortcutRegistryEntry, ShortcutRegistryError,
};
pub use size_changed::{SizeChangedLayoutNotification, SizeChangedLayoutNotifier};
pub use slotted_layout::{
    DuplicateRenderSlot, RepeatedSlotLayout, SlottedLayoutContext, SlottedRenderObjectWidget,
};
pub use spell_check::{
    DefaultSpellCheckProvider, SpellCheckConfiguration, SpellCheckConfigurationError,
    build_text_span_with_spell_check_suggestions,
};
pub use stateful_builder::{
    DependencyEffect, MountedState, StateSetter, StateSetterError, StatefulBuilder,
};
pub use status_transition::StatusTransitionWidget;
pub use svg::{Svg, SvgLoadError};
pub use system_context_menu::SystemContextMenu;
#[doc(hidden)]
pub use system_context_menu::SystemContextMenuRequest;
pub use text_selection_gestures::{
    TextSelectionGestureCallbacks, TextSelectionGestureDetector,
    TextSelectionGestureDetectorBuilder,
};
pub use text_selection_handles::{
    SELECTION_HANDLE_SIZE, TextSelectionHandle, TextSelectionHandleBuilder,
    TextSelectionHandleLayout, TextSelectionHandleViewport, TextSelectionHandles,
    TextSelectionHandlesBuilder, TextSelectionHandlesState,
};
pub use texture::{
    Texture, TextureAlreadyRegistered, TextureFrameNotifier, TextureRegistration, TextureRegistry,
};
pub use transient::{
    OverlayChildLayoutInfo, TransientAlignment, TransientDismissPolicy, TransientDismissReason,
    TransientPlacement, TransientPlacementInput, TransientPlacementMode, TransientPlacementResult,
    TransientSide, TransientSurfaceId, TransientSurfaceSnapshot, place_transient,
};
#[doc(hidden)]
pub use tree::CreationSite;
pub use tree::{
    AffineController, AffineParts, BoxFit, BuildContext, ColorFiltered,
    ConstraintOverflowDiagnostic, DEFAULT_DEBUG_IMAGE_OVERHEAD_ALLOWANCE, DebugOversizedImages,
    DecoratedBox, EditableText, EditableTextController, ElementRenderLookupError, FadeTransition,
    FlexOverflowDiagnostic, GlobalKey, GlobalKeyLifecycleEvent, GlobalKeyLifecyclePhase,
    GlobalKeyLifecycleTrace, GlobalObjectKey, Icon, Image, ImageAssetOptions, ImagePaintObserver,
    ImagePaintSizeInfo, ImageRepeat, Opacity, OpacityController, OversizedImageObserver,
    OversizedImageWarning, PathView, RichParagraph, RotationController, RotationTransition,
    ScaleController, ScaleTransition, SlideTransition, Text, TextFieldInputSnapshot,
    TextInputActionHint, TextInputTypeHint, ToolbarOptions, Transform, TransformScaleError,
    TranslationController, Widget,
};
pub use tree::{DisposableBuildContext, DisposableBuildContextError, RawGestureLayoutError};
pub use tree::{
    FloatingCaretGeometry, StackParentData, TextEditingCallback, TextEditingCallbackError,
};
pub use tree::{LayoutError, WidgetSite};
pub use tweens::{
    AlignmentDirectionalTween, AlignmentTween, BorderRadiusTween, BorderTween, BoxConstraintsTween,
    DecorationTween, EdgeInsetsDirectionalTween, EdgeInsetsTween, LerpTween,
    OptionalBorderRadiusTween, OptionalBorderTween, TextStyleTween,
};
pub use unique_widget::UniqueWidget;
pub use utilities::{
    Banner, BannerLocation, CheckedModeBanner, ErrorWidget, PerformanceOverlay,
    PerformanceOverlayOption,
};

// Internal implementation aliases.  These names are deliberately
// `pub(crate)`: sibling crates use the documented `internal` bridge instead
// of observing retained-tree implementation types as Widgets API.
pub(crate) use gestures::GestureCallbacks;
pub(crate) use tree::{Blur, BlurController, DropShadow, ExplicitSemantics, WidgetKind};

pub use tree::{
    debug_check_has_media_query, debug_check_has_table, debug_check_has_widgets_localizations,
    debug_children_have_duplicate_keys, debug_items_have_duplicate_keys,
    debug_widget_builder_value,
};
