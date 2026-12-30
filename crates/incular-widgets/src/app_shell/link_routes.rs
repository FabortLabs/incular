//! Brings the links that open the app to its outermost [`Router`](super::Router).

use super::router::{RouteInformation, RouteInformationProvider};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};
use url::Url;

/// A router that follows links for as long as this lives.
pub(super) struct LinkedRouter(Rc<dyn RouteInformationProvider>);

#[derive(Default)]
struct LinkRoutes {
    /// The outermost router comes first, because it is built first.
    routers: Vec<Weak<LinkedRouter>>,
    /// The last link from before there was a router.
    waiting: Option<RouteInformation>,
}

thread_local! {
    static ROUTES: RefCell<LinkRoutes> = RefCell::default();
}

impl LinkedRouter {
    /// Registers the router of `provider`, which must not have read its first
    /// route yet: a link that waits becomes that route. Returns whether one did.
    pub(super) fn register(provider: Rc<dyn RouteInformationProvider>) -> (Rc<Self>, bool) {
        let router = Rc::new(Self(provider));
        let waiting = ROUTES.with_borrow_mut(|routes| {
            routes.routers.retain(|router| router.strong_count() > 0);
            routes.routers.push(Rc::downgrade(&router));
            routes.waiting.take()
        });
        let waited = waiting.is_some();
        if let Some(route) = waiting {
            router.0.set_platform_route_information(route);
        }
        (router, waited)
    }
}

/// Has the outermost router follow `link`, or the first one to come.
pub fn follow_link(link: &Url) {
    let route = link_route(link);
    let router = ROUTES.with_borrow_mut(|routes| {
        let router = routes.routers.iter().find_map(Weak::upgrade);
        routes.waiting = router.is_none().then(|| route.clone());
        router
    });
    // Not while borrowed: the route may build another router.
    if let Some(router) = router {
        router.0.set_platform_route_information(route);
    }
}

/// The route a link names, with the whole link as its URI. The host of a web
/// address is the site, but in an app's own scheme it is where the path starts:
/// `notes://today/1` and `https://example.com/today/1` both lead to `/today/1`.
fn link_route(link: &Url) -> RouteInformation {
    let route = RouteInformation::from_uri(link.as_str());
    match link.host_str() {
        Some(host) if !matches!(link.scheme(), "http" | "https") => {
            let rest = route.location();
            // A bare host has the location "/".
            let rest = match rest.strip_prefix('/') {
                Some(after) if after.is_empty() || after.starts_with(['?', '#']) => after,
                _ => rest,
            };
            let location = format!("/{host}{rest}");
            RouteInformation::from_platform_uri(route.uri().to_owned(), location, None)
        }
        // `notes:today` has no slash at all.
        _ if link.cannot_be_a_base() => {
            let location = super::normalize_route_location(route.location());
            RouteInformation::from_platform_uri(route.uri().to_owned(), location, None)
        }
        _ => route,
    }
}
