use std::collections::hash_map::Entry;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

use serde_json::Value;

use super::route_data::normalize_location;
use super::{
    NAVIGATOR_SNAPSHOT_FORMAT_VERSION, NavigationRestoreReport, Navigator, NavigatorSnapshot, Page,
    PageKey, PendingRoute, RestorableNavigationError, RestorableRoute, RestorableRouteBuildError,
    RestorableRouteId, RestorableRouteRegistrationError, Route, RouteId, RouteSettings,
};

/// Maps external locations to declarative [`Page`] builders without coupling
/// navigation to URL, file-association, or platform APIs.
type PageBuilder = Rc<dyn Fn() -> Page>;
type RouteBuilders = Rc<RefCell<HashMap<String, PageBuilder>>>;
type NamedRouteGenerator = Rc<dyn Fn(&RouteSettings) -> Option<Route>>;

struct NamedPresentation {
    route: Route,
    key: Option<PageKey>,
}
type RestorableRouteBuilder =
    Rc<dyn Fn(&Value) -> Result<RestorablePresentation, RestorableRouteBuildError>>;

struct RestorablePresentation {
    route: Route,
    key: Option<PageKey>,
}
type RestorableRouteBuilders = Rc<RefCell<HashMap<RestorableRouteId, RestorableRouteDefinition>>>;

#[derive(Clone)]
struct RestorableRouteDefinition {
    builder: RestorableRouteBuilder,
    clear_scope_on_pop: bool,
}

#[derive(Clone, Default)]
pub struct RouteRegistry {
    builders: RouteBuilders,
    named_route_generator: Rc<RefCell<Option<NamedRouteGenerator>>>,
    restorable_builders: RestorableRouteBuilders,
}
impl RouteRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    pub fn register(&self, location: impl Into<String>, builder: impl Fn() -> Page + 'static) {
        let location = location.into();
        // Registered once and retained: resolve the builder's newest body on
        // each navigation so a hot patch reaches later pushes.
        let builder: PageBuilder = Rc::new(move || incular_core::hot_reload::call(&mut &builder));
        self.builders
            .borrow_mut()
            .insert(normalize_location(&location), builder);
    }
    #[must_use]
    pub fn resolve(&self, location: &str) -> Option<Page> {
        let builder = self
            .builders
            .borrow()
            .get(&normalize_location(location))
            .cloned()?;
        Some(builder())
    }
    /// Sets the fallback factory for named routes that have no registered
    /// page. It receives the exact requested settings and owns the returned
    /// route, including its settings, transition and presentation.
    pub fn set_on_generate_route(
        &self,
        generator: impl Fn(&RouteSettings) -> Option<Route> + 'static,
    ) {
        *self.named_route_generator.borrow_mut() = Some(Rc::new(move |settings| {
            incular_core::hot_reload::call_with(&mut &generator, settings)
        }));
    }

    fn resolve_navigation(
        &self,
        requested: &RouteSettings,
        explicit_settings: bool,
    ) -> Option<NamedPresentation> {
        let name = requested.name_option()?;
        if let Some(page) = self.resolve(name) {
            let key = page.key.clone();
            let mut route: Route = page.into();
            if explicit_settings {
                route = route.settings(requested.clone());
            }
            return Some(NamedPresentation { route, key });
        }
        let generator = self.named_route_generator.borrow().clone()?;
        generator(requested).map(|route| NamedPresentation { route, key: None })
    }

    pub fn navigate(&self, navigator: &Navigator, location: &str) -> Option<RouteId> {
        let p = self.resolve_navigation(&RouteSettings::new(location), false)?;
        Some(navigator.push_entry(p.route, None, p.key))
    }

    /// Resolves and pushes a named route with a typed result.
    pub fn navigate_with_result<T: 'static>(
        &self,
        navigator: &Navigator,
        location: &str,
    ) -> Option<PendingRoute<T>> {
        let p = self.resolve_navigation(&RouteSettings::new(location), false)?;
        Some(navigator.push_with_completion(p.route, p.key, None))
    }

    /// Pushes a named route with explicit settings, including arguments.
    pub fn navigate_with_settings<T: 'static>(
        &self,
        navigator: &Navigator,
        settings: RouteSettings,
    ) -> Option<PendingRoute<T>> {
        let p = self.resolve_navigation(&settings, true)?;
        Some(navigator.push_with_completion(p.route, p.key, None))
    }

    /// Resolves a named top replacement and returns its typed result.
    pub fn navigate_replacement_with_result<T: 'static>(
        &self,
        navigator: &Navigator,
        location: &str,
    ) -> Option<PendingRoute<T>> {
        let p = self.resolve_navigation(&RouteSettings::new(location), false)?;
        navigator.replace_keyed_with_pending(p.route, p.key, &mut None)
    }

    /// Pushes a named replacement with explicit settings.
    pub fn navigate_replacement_with_settings<T: 'static>(
        &self,
        navigator: &Navigator,
        settings: RouteSettings,
    ) -> Option<PendingRoute<T>> {
        let p = self.resolve_navigation(&settings, true)?;
        navigator.replace_keyed_with_pending(p.route, p.key, &mut None)
    }

    /// Resolves a named replacement with separate typed results for
    /// the outgoing and incoming routes.
    pub fn navigate_replacement_with_results<T: 'static, U: 'static>(
        &self,
        navigator: &Navigator,
        location: &str,
        outgoing: U,
    ) -> Result<PendingRoute<T>, U> {
        let Some(p) = self.resolve_navigation(&RouteSettings::new(location), false) else {
            return Err(outgoing);
        };
        navigator.replace_keyed_with_results(p.route, p.key, outgoing)
    }

    /// Pushes a named replacement with explicit settings and an independent
    /// typed result for the displaced route.
    pub fn navigate_replacement_with_settings_and_results<T: 'static, U: 'static>(
        &self,
        navigator: &Navigator,
        settings: RouteSettings,
        outgoing: U,
    ) -> Result<PendingRoute<T>, U> {
        let Some(p) = self.resolve_navigation(&settings, true) else {
            return Err(outgoing);
        };
        navigator.replace_keyed_with_results(p.route, p.key, outgoing)
    }

    /// Resolves a named push, pops the active route, then pushes the
    /// resolved route. An unresolved name leaves all existing routes intact.
    pub fn pop_and_navigate_with_result<T: 'static>(
        &self,
        navigator: &Navigator,
        location: &str,
    ) -> Option<PendingRoute<T>> {
        let p = self.resolve_navigation(&RouteSettings::new(location), false)?;
        navigator.pop_and_push_keyed_with_result(p.route, p.key)
    }

    /// Pops and pushes a named route with explicit settings.
    pub fn pop_and_navigate_with_settings<T: 'static>(
        &self,
        navigator: &Navigator,
        settings: RouteSettings,
    ) -> Option<PendingRoute<T>> {
        let p = self.resolve_navigation(&settings, true)?;
        navigator.pop_and_push_keyed_with_result(p.route, p.key)
    }

    /// Pushes a named route and retires the previous routes until the
    /// predicate accepts the new predecessor. An unresolved name does not
    /// change the navigator or any pending route result.
    pub fn navigate_and_remove_until(
        &self,
        navigator: &Navigator,
        location: &str,
        predicate: impl Fn(&Route) -> bool,
    ) -> Option<RouteId> {
        let p = self.resolve_navigation(&RouteSettings::new(location), false)?;
        Some(navigator.push_and_remove_until_with_recipe(p.route, None, p.key, predicate))
    }

    /// Resolves a named push before changing the history and returns the
    /// typed result of the newly pushed route, not any retired predecessor.
    pub fn navigate_and_remove_until_with_result<T: 'static>(
        &self,
        navigator: &Navigator,
        location: &str,
        predicate: impl Fn(&Route) -> bool,
    ) -> Option<PendingRoute<T>> {
        let p = self.resolve_navigation(&RouteSettings::new(location), false)?;
        Some(navigator.push_keyed_and_remove_until_with_result(p.route, p.key, predicate))
    }

    /// Pushes a named route with explicit settings before retiring the
    /// histories above the matching predecessor.
    pub fn navigate_and_remove_until_with_settings<T: 'static>(
        &self,
        navigator: &Navigator,
        settings: RouteSettings,
        predicate: impl Fn(&Route) -> bool,
    ) -> Option<PendingRoute<T>> {
        let p = self.resolve_navigation(&settings, true)?;
        Some(navigator.push_keyed_and_remove_until_with_result(p.route, p.key, predicate))
    }

    /// Registers a route builder that may be written into a
    /// [`NavigatorSnapshot`].
    ///
    /// The closure remains live application code and is never serialized. It
    /// runs when a registered route is pushed or when a saved recipe is
    /// resolved. It validates the JSON arguments before producing a [`Page`].
    /// A duplicate stable ID is rejected rather than silently replacing a
    /// restored route with a different page.
    pub fn register_restorable(
        &self,
        route_id: impl AsRef<str>,
        builder: impl Fn(&Value) -> Result<Page, RestorableRouteBuildError> + 'static,
    ) -> Result<RestorableRouteId, RestorableRouteRegistrationError> {
        self.register_restorable_with_scope_cleanup(route_id, false, builder)
    }

    /// Registers a restorable route whose stable scope key should be removed
    /// after an explicit permanent [`Navigator::pop`].
    ///
    /// This lifecycle policy applies only when a scope key was supplied while
    /// navigating. Declarative page reconciliation never invokes it, avoiding
    /// accidental deletion when a route is temporarily absent from a build.
    pub fn register_restorable_with_scope_cleanup(
        &self,
        route_id: impl AsRef<str>,
        clear_scope_on_pop: bool,
        builder: impl Fn(&Value) -> Result<Page, RestorableRouteBuildError> + 'static,
    ) -> Result<RestorableRouteId, RestorableRouteRegistrationError> {
        let builder: RestorableRouteBuilder = Rc::new(move |arguments| {
            let page = incular_core::hot_reload::call_with(&mut &builder, arguments)?;
            Ok(RestorablePresentation {
                key: page.key.clone(),
                route: page.into(),
            })
        });
        self.register_restorable_definition(route_id, clear_scope_on_pop, builder)
    }

    /// Registers a fresh [`Route`] factory instead of a page factory.
    ///
    /// Use it for a restorable modal or any other route whose transition,
    /// barrier, or focus configuration is owned by a Route builder. Only
    /// the stable ID and serialized arguments are persisted, not the route
    /// or its callbacks.
    pub fn register_restorable_route(
        &self,
        route_id: impl AsRef<str>,
        builder: impl Fn(&Value) -> Result<Route, RestorableRouteBuildError> + 'static,
    ) -> Result<RestorableRouteId, RestorableRouteRegistrationError> {
        self.register_restorable_route_with_scope_cleanup(route_id, false, builder)
    }

    /// Registers a route factory and the same optional scope cleanup policy
    /// used by [`Self::register_restorable_with_scope_cleanup`].
    pub fn register_restorable_route_with_scope_cleanup(
        &self,
        route_id: impl AsRef<str>,
        clear_scope_on_pop: bool,
        builder: impl Fn(&Value) -> Result<Route, RestorableRouteBuildError> + 'static,
    ) -> Result<RestorableRouteId, RestorableRouteRegistrationError> {
        let builder: RestorableRouteBuilder = Rc::new(move |arguments| {
            Ok(RestorablePresentation {
                route: incular_core::hot_reload::call_with(&mut &builder, arguments)?,
                key: None,
            })
        });
        self.register_restorable_definition(route_id, clear_scope_on_pop, builder)
    }

    fn register_restorable_definition(
        &self,
        route_id: impl AsRef<str>,
        clear_scope_on_pop: bool,
        builder: RestorableRouteBuilder,
    ) -> Result<RestorableRouteId, RestorableRouteRegistrationError> {
        let route_id = RestorableRouteId::new(route_id)
            .map_err(RestorableRouteRegistrationError::InvalidRouteId)?;
        let mut builders = self.restorable_builders.borrow_mut();
        match builders.entry(route_id.clone()) {
            Entry::Occupied(_) => Err(RestorableRouteRegistrationError::DuplicateRouteId(route_id)),
            Entry::Vacant(slot) => {
                slot.insert(RestorableRouteDefinition {
                    builder,
                    clear_scope_on_pop,
                });
                Ok(route_id)
            }
        }
    }

    /// Returns whether a stable route ID is currently registered for safe
    /// restoration.
    #[must_use]
    pub fn is_restorable_registered(&self, route_id: &RestorableRouteId) -> bool {
        self.restorable_builders.borrow().contains_key(route_id)
    }

    /// Builds and pushes a registered restorable route.
    ///
    /// The arguments and optional route state are JSON values so the returned
    /// stack snapshot is self-contained and does not capture this builder
    /// closure or its widget tree.
    pub fn navigate_restorable(
        &self,
        navigator: &Navigator,
        route: RestorableRoute,
    ) -> Result<RouteId, RestorableNavigationError> {
        let (presentation, recipe) = self.build_restorable(route)?;
        Ok(navigator.push_registered_restorable(presentation.route, recipe, presentation.key))
    }

    /// Pushes a registered page or route and retires routes above the
    /// matching predecessor. A missing registration or invalid recipe
    /// leaves the previous history and its pending results untouched.
    pub fn navigate_restorable_and_remove_until(
        &self,
        navigator: &Navigator,
        route: RestorableRoute,
        predicate: impl Fn(&Route) -> bool,
    ) -> Result<RouteId, RestorableNavigationError> {
        let (presentation, recipe) = self.build_restorable(route)?;
        Ok(navigator.push_and_remove_until_with_recipe(
            presentation.route,
            Some(recipe),
            presentation.key,
            predicate,
        ))
    }

    /// Replaces a live route with a registered, persistent route and
    /// completes the previous route's awaiter without a value. A stale
    /// target returns None and does not run the registered builder.
    pub fn replace_restorable(
        &self,
        navigator: &Navigator,
        old: RouteId,
        route: RestorableRoute,
    ) -> Result<Option<RouteId>, RestorableNavigationError> {
        if navigator.lifetime_of(old).is_none() {
            return Ok(None);
        }
        let (presentation, recipe) = self.build_restorable(route)?;
        Ok(navigator.replace_registered_restorable(
            old,
            presentation.route,
            recipe,
            presentation.key,
        ))
    }

    fn build_restorable(
        &self,
        route: RestorableRoute,
    ) -> Result<(RestorablePresentation, RestorableRoute), RestorableNavigationError> {
        let definition = self
            .restorable_builders
            .borrow()
            .get(&route.route_id)
            .cloned()
            .ok_or_else(|| RestorableNavigationError::UnknownRoute(route.route_id.clone()))?;
        let presentation = (definition.builder)(&route.arguments)
            .map_err(RestorableNavigationError::BuildFailed)?;
        Ok((
            presentation,
            route.with_registered_scope_cleanup(definition.clear_scope_on_pop),
        ))
    }

    /// Restores the longest valid prefix of `snapshot` into `navigator`.
    ///
    /// An unknown route or invalid arguments truncates the saved stack at that
    /// entry. If its root cannot be rebuilt, the current navigator remains
    /// untouched so an application-provided initial route stays valid. Use
    /// [`Self::restore_navigator_or`] when the navigator may start empty and a
    /// fallback root must be installed explicitly.
    pub fn restore_navigator(
        &self,
        navigator: &Navigator,
        snapshot: &NavigatorSnapshot,
    ) -> NavigationRestoreReport {
        if snapshot.format_version != NAVIGATOR_SNAPSHOT_FORMAT_VERSION {
            return NavigationRestoreReport {
                unsupported_format: true,
                invalid_routes: snapshot.routes.len(),
                ..NavigationRestoreReport::default()
            };
        }

        let requested_len = match snapshot.active_route {
            Some(active_route) if active_route < snapshot.routes.len() => active_route + 1,
            Some(_) => {
                return NavigationRestoreReport {
                    invalid_routes: snapshot.routes.len(),
                    ..NavigationRestoreReport::default()
                };
            }
            None => snapshot.routes.len(),
        };
        let mut restored = Vec::with_capacity(requested_len);
        let mut invalid_routes = snapshot.routes.len().saturating_sub(requested_len);
        for (index, route) in snapshot.routes.iter().take(requested_len).enumerate() {
            let Some(definition) = self
                .restorable_builders
                .borrow()
                .get(&route.route_id)
                .cloned()
            else {
                invalid_routes += requested_len - index;
                break;
            };
            let Ok(presentation) = (definition.builder)(&route.arguments) else {
                invalid_routes += requested_len - index;
                break;
            };
            restored.push((
                presentation.route,
                route
                    .clone()
                    .with_registered_scope_cleanup(definition.clear_scope_on_pop),
            ));
        }

        let restored_routes = restored.len();
        if restored_routes != 0 {
            navigator.replace_with_restored_routes(restored);
        }
        NavigationRestoreReport {
            restored_routes,
            invalid_routes,
            ..NavigationRestoreReport::default()
        }
    }

    /// Restores a navigator and installs `fallback` when no saved root can be
    /// rebuilt. This is the recommended startup API for a navigator that has
    /// not already been initialized with a valid root page.
    pub fn restore_navigator_or(
        &self,
        navigator: &Navigator,
        snapshot: &NavigatorSnapshot,
        fallback: impl FnOnce() -> Page,
    ) -> NavigationRestoreReport {
        let mut report = self.restore_navigator(navigator, snapshot);
        if report.restored_routes == 0 {
            navigator.replace_with_fallback(fallback());
            report.used_fallback = true;
        }
        report
    }
}
