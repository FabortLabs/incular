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
/// The router that mounts first takes the address. While its provider lives,
/// others keep their routes in memory everywhere, so a router inside a page of
/// another one leaves the address alone.
#[derive(Clone, Default)]
pub struct HostRouteInformationProvider(Rc<Connection>);

#[derive(Default)]
struct Connection {
    routes: MemoryRouteInformationProvider,
    /// A router listens, so the address may be connected.
    is_followed: Cell<bool>,
    is_named: Cell<bool>,
    host: RefCell<Option<Host>>,
}

struct Host {
    provider: Rc<dyn RouteInformationProvider>,
    _routes: RouteInformationSubscription,
}

impl HostRouteInformationProvider {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps other routers off the address if none has it yet. For a router
    /// that writes it with another provider.
    pub fn reserve(&self) {
        HISTORY.with_borrow_mut(|history| history.claim(&self.0));
    }
}

impl HostHistory {
    /// Whether the address is `connection`'s now.
    fn claim(&mut self, connection: &Rc<Connection>) -> bool {
        if self.router.strong_count() == 0 {
            self.router = Rc::downgrade(connection);
        }
        self.router.ptr_eq(&Rc::downgrade(connection))
    }
}

impl Connection {
    fn open(&self, connect: &Connect) {
        let provider = connect();
        let route = provider.names_route().then(|| provider.value());
        let routes = self.routes.clone();
        let subscription = provider.subscribe(Rc::new(move |route| routes.set_value(route)));
        *self.host.borrow_mut() = Some(Host {
            provider,
            _routes: subscription,
        });
        if let Some(route) = route {
            self.is_named.set(true);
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
    let router = router.filter(|router| router.is_followed.get());
    if let Some(router) = router {
        router.open(&connect);
    }
}

impl RouteInformationProvider for HostRouteInformationProvider {
    fn value(&self) -> RouteInformation {
        self.0.routes.value()
    }

    fn names_route(&self) -> bool {
        self.0.is_named.get() || self.0.routes.names_route()
    }

    fn set_platform_route_information(&self, information: RouteInformation) {
        self.0.routes.set_platform_route_information(information);
    }

    fn subscribe(&self, listener: RouteInformationListener) -> RouteInformationSubscription {
        if !self.0.is_followed.replace(true) {
            let connect = HISTORY.with_borrow_mut(|history| {
                history
                    .claim(&self.0)
                    .then(|| history.connect.clone())
                    .flatten()
            });
            // Before the listener, which reads the first route itself.
            if let Some(connect) = connect {
                self.0.open(&connect);
            }
        }
        self.0.routes.subscribe(listener)
    }

    fn router_reports_new_route_information(
        &self,
        information: RouteInformation,
        reporting: RouteInformationReportingType,
    ) -> Result<(), RouterError> {
        self.0.routes.accept(information.clone());
        match self.0.host.borrow().as_ref() {
            Some(host) => host
                .provider
                .router_reports_new_route_information(information, reporting),
            None => Ok(()),
        }
    }
}
