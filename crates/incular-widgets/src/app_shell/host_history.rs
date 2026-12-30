//! The address and history of the page that hosts the app, for the router that
//! takes them first.

use super::router::{
    MemoryRouteInformationProvider, RouteInformation, RouteInformationListener,
    RouteInformationProvider, RouteInformationReportingType, RouteInformationSubscription,
    RouterError,
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

type Connect = Rc<dyn Fn() -> Rc<dyn RouteInformationProvider>>;

#[derive(Default)]
struct HostHistory {
    connect: Option<Connect>,
    /// An app has one address, so only one router can write it.
    router: Weak<Connection>,
}

thread_local! {
    static HISTORY: RefCell<HostHistory> = RefCell::default();
}

/// Follows the browser's address bar and history where the app runs in a page,
/// and keeps routes in memory elsewhere.
///
/// While one lives, others keep their routes in memory everywhere.
#[derive(Clone)]
pub struct HostRouteInformationProvider {
    routes: MemoryRouteInformationProvider,
    connection: Rc<Connection>,
}

#[derive(Default)]
struct Connection {
    routes: MemoryRouteInformationProvider,
    host: RefCell<Option<Host>>,
    reported: Cell<bool>,
}

struct Host {
    provider: Rc<dyn RouteInformationProvider>,
    _routes: RouteInformationSubscription,
}

impl HostRouteInformationProvider {
    #[must_use]
    pub fn new() -> Self {
        let connection = Rc::<Connection>::default();
        let connect = HISTORY.with_borrow_mut(|history| {
            if history.router.strong_count() > 0 {
                return None;
            }
            history.router = Rc::downgrade(&connection);
            history.connect.clone()
        });
        if let Some(connect) = connect {
            connection.open(&connect);
        }
        Self {
            routes: connection.routes.clone(),
            connection,
        }
    }
}

impl Default for HostRouteInformationProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl Connection {
    fn open(&self, connect: &Connect) {
        let provider = connect();
        let route = provider.value();
        let routes = self.routes.clone();
        let subscription = provider.subscribe(Rc::new(move |route| routes.set_value(route)));
        *self.host.borrow_mut() = Some(Host {
            provider,
            _routes: subscription,
        });
        if route != RouteInformation::default() {
            self.routes.set_value(route);
        }
    }
}

/// Has the app's router use the provider that `connect` makes, now or once
/// there is a router. For hosts, before the first frame.
pub fn connect_host_history(connect: impl Fn() -> Rc<dyn RouteInformationProvider> + 'static) {
    let connect: Connect = Rc::new(connect);
    let router = HISTORY.with_borrow_mut(|history| {
        history.connect = Some(connect.clone());
        history.router.upgrade()
    });
    if let Some(router) = router {
        router.open(&connect);
    }
}

impl RouteInformationProvider for HostRouteInformationProvider {
    fn value(&self) -> RouteInformation {
        self.routes.value()
    }

    fn set_platform_route_information(&self, information: RouteInformation) {
        self.routes.set_platform_route_information(information);
    }

    fn subscribe(&self, listener: RouteInformationListener) -> RouteInformationSubscription {
        self.routes.subscribe(listener)
    }

    fn router_reports_new_route_information(
        &self,
        information: RouteInformation,
        reporting: RouteInformationReportingType,
    ) -> Result<(), RouterError> {
        self.routes.accept(information.clone());
        let host = self.connection.host.borrow();
        let Some(host) = host.as_ref() else {
            return Ok(());
        };
        // Where the app starts is no step that Back should return over.
        let reporting = if self.connection.reported.replace(true) {
            reporting
        } else {
            RouteInformationReportingType::Neglect
        };
        host.provider
            .router_reports_new_route_information(information, reporting)
    }
}
