//! Stack navigation, deep-link routing, route transitions, and overlays.
//!
//! The subsystem depends one-way on widget descriptions and retained
//! transition layers. It owns no widget tree or renderer state.

mod general_dialog;
mod hero_controller;
mod local_history;
mod navigator;
mod navigator_widget;
mod overlay_lookup;
mod page_transitions;
mod pop_error;
mod predictive_back;
mod presentation;
mod registry;
mod restorable_route_future;
mod restoration_binding;
mod route_data;
mod route_lifecycle;
mod route_observer;
mod route_restoration_id;
mod route_result;
mod route_secondary;
mod transition_delegate;
mod typed_routes;

pub use general_dialog::{
    GeneralDialog, GeneralDialogError, RawDialogRoute, RouteBarrierBuilder, RouteBarrierDetails,
};
#[doc(hidden)]
pub use hero_controller::HeroControllerAttachment;
pub use hero_controller::{HeroController, HeroControllerScope};
pub use incular_widgets::InitialRouteWarning;
pub use local_history::LocalHistoryEntry;
#[doc(hidden)]
pub use navigator::NavigatorObserverMount;
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use navigator::RouteAllocation;
pub use navigator::{
    BackAttachError, BackDispatchReport, BackDispatcher, DeclarativePagesError, DuplicatePageKey,
    NavigationEvent, Navigator, NavigatorObserver, NavigatorObserverCallbacks, PendingRoute,
    PopDecision, PopResult, RouteAnnouncement, RouteLifetime, RouteLifetimeSubscription,
    UserGestureEvent, UserGestureObserver,
};
#[doc(hidden)]
pub use navigator_widget::NavigatorHost;
#[doc(hidden)]
pub use page_transitions::fade_upwards;
pub use pop_error::NavigatorPopResultError;
pub use presentation::{
    BottomSheet, BottomSheetBuilder, DelegatedTransition, Dialog, DialogBuilder, ModalBarrier,
    ModalBarrierBuilder, Overlay, OverlayEntry, OverlayEntryBuilder, OverlayEntryId,
    OverlayEntryLifecycleError, OverlayInsertError, OverlayInsertPosition, Page,
    PageDescriptorBuilder, PageRouteBuilder, PageRouteDescriptorBuilder, PageTransitionBuilder,
    Route, RouteAnimation, RouteBuilder, RoutePresentation, RouteTransition,
};
pub use registry::{InitialRouteError, InitialRouteErrorKind, InitialRouteReport, RouteRegistry};
pub use restorable_route_future::{RestorableRouteFuture, RestorableRouteFutureError};
pub use restoration_binding::NavigatorRestoration;
pub use route_data::{
    NAVIGATOR_SNAPSHOT_FORMAT_VERSION, NavigationRestoreReport, NavigatorSnapshot, PageKey,
    PageKeyError, RestorableNavigationError, RestorableRoute, RestorableRouteBuildError,
    RestorableRouteId, RestorableRouteIdError, RestorableRouteRegistrationError, RouteId,
    RouteScopeKey, RouteScopeKeyError, RouteSettings,
};
pub use route_observer::{
    ModalRoute, RouteAware, RouteAwareCallbacks, RouteObserver, RoutePopDisposition,
};
pub use transition_delegate::{
    DefaultTransitionDelegate, ExitingPageRoute, PageEntering, PageExiting, PageRouteRecord,
    PageTransition, PageTransitionDecisions, TransitionDelegate,
};

pub use route_lifecycle::{RouteLifecycle, RoutePresentationCompletion};
pub use route_restoration_id::RouteRestorationId;
pub use route_result::RouteResult;
pub use typed_routes::{AppRouter, RouteError, RouteParam, RouterTabs, Routes};
#[doc(hidden)]
pub use typed_routes::{RouteReader, RouteWriter};
