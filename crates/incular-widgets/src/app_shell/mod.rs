//! Application and multi-view shell widgets.

use crate::{
    CheckedModeBanner, Directionality, ErrorWidget, Localizations, MediaQuery, SizedBox, Widget,
};

mod app;
mod host_history;
mod link_routes;
pub use link_routes::follow_link;
mod platform_route_provider;
mod route_uri;
mod router;
mod title;
mod view;
pub(crate) use view::{HostAuxiliaryViews, HostViewScope};
mod window_chrome;
pub(crate) mod window_scope;
mod windows;
pub(crate) use windows::HostWindows;

pub use app::{
    ApplicationBootstrapHost, ApplicationBootstrapOptions, ApplicationBootstrapSpec,
    InitialRouteWarning, WidgetsApp, WidgetsAppController, WidgetsAppData, WidgetsAppRouterOptions,
};
pub use host_history::{HostRouteInformationProvider, connect_host_history};
pub use platform_route_provider::{PlatformRouteInformationProvider, RouteHistoryTask};
pub(crate) use router::RouterScope;
pub use router::{
    BackButtonDispatcher, BackCallbackSubscription, BasicRouterDelegate, ChildBackButtonDispatcher,
    ClosureRouteInformationParser, MemoryRouteInformationProvider, NavigationNotification,
    NavigationNotificationKind, NavigationNotificationListener, NavigationNotificationSubscription,
    RootBackButtonDispatcher, RouteInformation, RouteInformationListener, RouteInformationParser,
    RouteInformationProvider, RouteInformationReportingType, RouteInformationSubscription,
    RouteWork, Router, RouterConfig, RouterData, RouterDelegate, RouterDelegateListener,
    RouterDelegateSubscription, RouterError, RouterHistory, StringRouteInformationParser,
    normalize_route_location,
};
pub(crate) use title::MountedTitle;
pub use title::{
    MissingApplicationTitle, NoopWindowChromeSink, Title, TitleController, TitleData, TitleError,
    WindowChromeSink,
};
pub use view::{
    AuxiliaryViewError, AuxiliaryViewHandle, AuxiliaryViewHost, AuxiliaryViewOutcome,
    AuxiliaryViewRequest, NoopAuxiliaryViewHost, View, ViewAnchor, ViewAnchorController,
    ViewAnchorData, ViewAnchorSubscription, ViewCollection, ViewController, ViewData, ViewEvent,
    ViewId, ViewLifecycle, ViewMetrics, ViewSubscription,
};
pub use window_chrome::{WindowDragRegion, WindowResizeRegion};

pub use window_scope::{WindowScope, WindowScopeData};
pub use windows::{WindowController, WindowDelegate, WindowHost, WindowOpenError, WindowRegistry};

pub use incular_platform::{
    WindowPositioner, WindowPositionerAnchor, WindowPositionerConstraintAdjustment,
};
