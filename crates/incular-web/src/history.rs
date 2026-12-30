//! Browser session history as router route information.

use std::{borrow::Cow, fmt};

use incular_widgets::{
    MemoryRouteInformationProvider, RouteInformation, RouteInformationListener,
    RouteInformationProvider, RouteInformationReportingType, RouteInformationSubscription,
    RouterError,
};

/// How a route location is written into the page URL.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UrlStrategy {
    /// The route lives in the fragment (`/index.html#/settings`). Works on
    /// any static file host, because the server only ever sees the page.
    #[default]
    Hash,
    /// The route is the URL path (`/settings`). The server must answer every
    /// route path with the application page.
    ///
    /// An application that is not served from the site root names its
    /// directory in the page, as in `<base href="/app/">`, which `base` under
    /// `[web]` in `Incular.toml` writes. Routes are then read and written below
    /// it: `/settings` is `/app/settings`. Without a `<base>` they start at the
    /// site root.
    Path,
}

impl UrlStrategy {
    /// The route that the page at `url` shows. `base` is the page's base URL
    /// if it has a `<base href>`. A path outside the base is read whole.
    #[doc(hidden)]
    #[must_use]
    pub fn route_at(self, url: &str, base: Option<&str>) -> String {
        match self {
            Self::Hash => url
                .split_once('#')
                .map_or("", |(_, fragment)| fragment.trim_start_matches('#'))
                .to_owned(),
            Self::Path => {
                let (origin, path) = split_origin(url);
                let route = path
                    .strip_prefix(base_directory(origin, base))
                    .filter(|route| route.is_empty() || route.starts_with(['/', '?', '#']))
                    .unwrap_or(path);
                with_leading_slash(route).into_owned()
            }
        }
    }

    /// The URL of the page at `url` once it shows `route`. It is absolute, as
    /// the browser resolves a relative one against the `<base href>`.
    #[doc(hidden)]
    #[must_use]
    pub fn url_for(self, route: &str, url: &str, base: Option<&str>) -> String {
        match self {
            Self::Hash => {
                let page = url.split_once('#').map_or(url, |(page, _)| page);
                format!("{page}#{route}")
            }
            Self::Path => {
                let (origin, _) = split_origin(url);
                let directory = base_directory(origin, base);
                format!("{origin}{directory}{}", with_leading_slash(route))
            }
        }
    }
}

/// Splits a serialized URL before its path.
fn split_origin(url: &str) -> (&str, &str) {
    let path = url.find("://").map_or(url.len(), |scheme| {
        let host = scheme + "://".len();
        url[host..]
            .find(['/', '?', '#'])
            .map_or(url.len(), |length| host + length)
    });
    url.split_at(path)
}

/// The path of the directory that `base` names, without its last slash. A
/// base on another origin only says where the page's files are.
fn base_directory<'a>(origin: &str, base: Option<&'a str>) -> &'a str {
    base.map(split_origin)
        .filter(|(base_origin, _)| *base_origin == origin)
        .and_then(|(_, path)| path.split(['?', '#']).next())
        .and_then(|path| path.rsplit_once('/'))
        .map_or("", |(directory, _)| directory)
}

fn with_leading_slash(route: &str) -> Cow<'_, str> {
    if route.starts_with('/') {
        Cow::Borrowed(route)
    } else {
        Cow::Owned(format!("/{route}"))
    }
}

/// A [`RouteInformationProvider`] backed by the page's session history.
///
/// The router starts at the route in the page URL, so links and reloads open
/// the route they name. Routes the application navigates to become history
/// entries, and the browser's back and forward buttons deliver the entry
/// they move to as a platform route. Route state is stored in the history
/// entry as JSON.
///
/// Off the browser target this behaves like a
/// [`MemoryRouteInformationProvider`] starting at `/`, so the same
/// application code builds for native windows.
#[derive(Clone)]
pub struct BrowserRouteInformationProvider {
    routes: MemoryRouteInformationProvider,
    strategy: UrlStrategy,
    #[cfg(target_arch = "wasm32")]
    _history: std::rc::Rc<page::HistoryListener>,
}

impl BrowserRouteInformationProvider {
    /// Keeps routes in the URL fragment.
    #[must_use]
    pub fn new() -> Self {
        Self::with_strategy(UrlStrategy::Hash)
    }

    /// Keeps routes in the URL as `strategy` describes.
    #[must_use]
    pub fn with_strategy(strategy: UrlStrategy) -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            let routes = MemoryRouteInformationProvider::new(page::read(strategy));
            Self {
                _history: page::HistoryListener::install(routes.clone(), strategy),
                routes,
                strategy,
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        Self {
            routes: MemoryRouteInformationProvider::root(),
            strategy,
        }
    }

    /// Returns how routes are written into the page URL.
    #[must_use]
    pub fn strategy(&self) -> UrlStrategy {
        self.strategy
    }
}

impl Default for BrowserRouteInformationProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for BrowserRouteInformationProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BrowserRouteInformationProvider")
            .field("value", &self.routes.value())
            .field("strategy", &self.strategy)
            .finish_non_exhaustive()
    }
}

impl RouteInformationProvider for BrowserRouteInformationProvider {
    fn value(&self) -> RouteInformation {
        self.routes.value()
    }

    #[cfg(target_arch = "wasm32")]
    fn names_route(&self) -> bool {
        // `#/` is a route, no fragment is none. The path always has a `/`.
        match self.strategy {
            UrlStrategy::Hash => !page::location(self.strategy).is_empty(),
            UrlStrategy::Path => page::location(self.strategy) != "/",
        }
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
        #[cfg(target_arch = "wasm32")]
        page::report(&information, reporting, self.strategy)?;
        self.routes
            .router_reports_new_route_information(information, reporting)
    }
}

#[cfg(target_arch = "wasm32")]
mod page {
    use incular_widgets::{
        MemoryRouteInformationProvider, RouteInformation, RouteInformationReportingType,
        RouterError,
    };
    use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};

    use super::UrlStrategy;

    /// Delivers history traversal to the provider until dropped.
    pub(super) struct HistoryListener {
        callback: Closure<dyn FnMut(web_sys::Event)>,
    }

    impl HistoryListener {
        pub(super) fn install(
            routes: MemoryRouteInformationProvider,
            strategy: UrlStrategy,
        ) -> std::rc::Rc<Self> {
            let callback = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                routes.set_value(read(strategy));
                crate::wake_host();
            });
            if let Some(window) = web_sys::window() {
                // Traversal, and fragment edits in the address bar, both
                // arrive as `popstate`.
                let _ = window.add_event_listener_with_callback(
                    "popstate",
                    callback.as_ref().unchecked_ref(),
                );
            }
            std::rc::Rc::new(Self { callback })
        }
    }

    impl Drop for HistoryListener {
        fn drop(&mut self) {
            if let Some(window) = web_sys::window() {
                let _ = window.remove_event_listener_with_callback(
                    "popstate",
                    self.callback.as_ref().unchecked_ref(),
                );
            }
        }
    }

    /// Reads the route the page URL and current history entry name.
    pub(super) fn read(strategy: UrlStrategy) -> RouteInformation {
        let Some(window) = web_sys::window() else {
            return RouteInformation::default();
        };
        let state = window
            .history()
            .ok()
            .and_then(|history| history.state().ok())
            .and_then(|state| state_to_json(&state));
        let (url, base) = address(&window);
        RouteInformation::with_state(strategy.route_at(&url, base.as_deref()), state)
    }

    /// The route in the page's address, empty when a hash address has none.
    pub(super) fn location(strategy: UrlStrategy) -> String {
        web_sys::window().map_or_else(String::new, |window| {
            let (url, base) = address(&window);
            strategy.route_at(&url, base.as_deref())
        })
    }

    /// The page's URL, and its base URL if it has a `<base href>`. Without
    /// one the base URL is only the page's own, which says nothing about
    /// where the application is.
    fn address(window: &web_sys::Window) -> (String, Option<String>) {
        let base = window
            .document()
            .filter(|document| matches!(document.query_selector("base[href]"), Ok(Some(_))))
            .and_then(|document| document.base_uri().ok().flatten());
        (window.location().href().unwrap_or_default(), base)
    }

    /// Writes a route the router chose into session history.
    pub(super) fn report(
        information: &RouteInformation,
        reporting: RouteInformationReportingType,
        strategy: UrlStrategy,
    ) -> Result<(), RouterError> {
        let window = web_sys::window().ok_or_else(|| RouterError::Provider("no window".into()))?;
        let history = window
            .history()
            .map_err(|error| RouterError::Provider(format!("{error:?}")))?;
        let (page, base) = address(&window);
        let url = strategy.url_for(information.location(), &page, base.as_deref());
        let state = information
            .state()
            .and_then(json_to_state)
            .unwrap_or(JsValue::NULL);
        // The router also reports the route it was just given, after a
        // traversal or at startup; that must not add an entry.
        let current = RouteInformation::new(strategy.route_at(&page, base.as_deref()));
        let replace = match reporting {
            RouteInformationReportingType::None => current.same_history_location(information),
            RouteInformationReportingType::Neglect => true,
            RouteInformationReportingType::Navigate => false,
        };
        let result = if replace {
            history.replace_state_with_url(&state, "", Some(&url))
        } else {
            history.push_state_with_url(&state, "", Some(&url))
        };
        result.map_err(|error| RouterError::Provider(format!("{error:?}")))
    }

    fn state_to_json(state: &JsValue) -> Option<serde_json::Value> {
        if state.is_null() || state.is_undefined() {
            return None;
        }
        let text = js_sys::JSON::stringify(state).ok()?.as_string()?;
        serde_json::from_str(&text).ok()
    }

    fn json_to_state(value: &serde_json::Value) -> Option<JsValue> {
        js_sys::JSON::parse(&serde_json::to_string(value).ok()?).ok()
    }
}
