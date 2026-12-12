use std::{cell::RefCell, collections::HashMap, rc::Rc};
use std::{collections::hash_map::Entry, fmt};

use incular_core::{
    DiagnosticLevel, DiagnosticValue, DiagnosticsNode, DiagnosticsProperty, DiagnosticsTreeStyle,
    ErrorDiagnostic,
};
use incular_widgets::InitialRouteWarning;
use serde_json::{Value, json};

use super::route_data::{PageRestorationGroup, normalize_location};
use super::{
    NAVIGATOR_SNAPSHOT_FORMAT_VERSION, NavigationRestoreReport, Navigator, NavigatorSnapshot, Page,
    PageKey, PendingRoute, RestorableNavigationError, RestorableRoute, RestorableRouteBuildError,
    RestorableRouteId, RestorableRouteRegistrationError, Route, RouteId, RouteSettings,
};

/// Maps external locations to declarative [`Page`] builders without coupling
/// navigation to URL, file-association, or platform APIs.
type PageBuilder = Rc<dyn Fn() -> Page>;
type RouteBuilders = Rc<RefCell<HashMap<String, PageBuilder>>>;
type RouteGenerator = Rc<dyn Fn(&RouteSettings) -> Option<Route>>;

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

/// The routes installed at startup, plus a recoverable deep-link warning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialRouteReport {
    pub routes: Vec<RouteId>,
    pub warning: Option<InitialRouteWarning>,
}

/// A startup stack could not be installed. Existing history is untouched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialRouteError {
    kind: InitialRouteErrorKind,
    navigator: InitializedNavigatorState,
}

/// Reasons why named-route startup cannot proceed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitialRouteErrorKind {
    AlreadyInitialized,
    NoGenerator,
    GeneratorReturnedNone,
    UnknownRouteReturnedNone,
    UnrestorableGeneratedInitialRoutes,
}

/// A snapshot of the failing navigator's identity, without keeping it alive.
#[derive(Clone, Debug, PartialEq, Eq)]
struct InitializedNavigatorState(u32);

impl DiagnosticValue for InitializedNavigatorState {
    const TYPE_NAME: &'static str = "NavigatorState";

    fn to_diagnostic_json(&self) -> Value {
        json!(self.diagnostic_text())
    }

    fn diagnostic_text(&self) -> String {
        format!(
            "NavigatorState#{:05x}(lifecycle state: initialized)",
            self.0
        )
    }
}

impl InitialRouteError {
    pub(crate) fn new(navigator: &Navigator, kind: InitialRouteErrorKind) -> Self {
        Self {
            kind,
            navigator: InitializedNavigatorState(navigator.diagnostic_short_id()),
        }
    }

    #[must_use]
    pub fn kind(&self) -> InitialRouteErrorKind {
        self.kind
    }

    pub(crate) fn diagnostic_sections(&self) -> (&'static str, Option<&'static str>) {
        use InitialRouteErrorKind as Kind;
        match self.kind {
            Kind::AlreadyInitialized => (
                "Cannot install initial routes into a nonempty navigator.",
                None,
            ),
            Kind::NoGenerator => (
                "Navigator.onGenerateRoute was null, but the route named \"/\" was referenced.",
                Some(
                    "To use the Navigator API with named routes (pushNamed, pushReplacementNamed, or pushNamedAndRemoveUntil), the Navigator must be provided with an onGenerateRoute handler.",
                ),
            ),
            Kind::GeneratorReturnedNone => (
                "Navigator.onGenerateRoute returned null when requested to build route \"/\".",
                Some(
                    "The onGenerateRoute callback must never return null, unless an onUnknownRoute callback is provided as well.",
                ),
            ),
            Kind::UnknownRouteReturnedNone => (
                "Navigator.onUnknownRoute returned null when requested to build route \"/\".",
                Some("The onUnknownRoute callback must never return null."),
            ),
            Kind::UnrestorableGeneratedInitialRoutes => (
                "All routes returned by onGenerateInitialRoutes are not restorable.",
                Some(
                    "Give generated initial routes named RouteSettings and register those names as restorable route factories in the app's routes table.",
                ),
            ),
        }
    }

    /// The Flutter-style ordered summary, description and typed state
    /// property attached to a required-root generation failure.
    #[must_use]
    pub fn to_diagnostics_node(&self) -> DiagnosticsNode {
        let (summary, description) = self.diagnostic_sections();
        let mut parts =
            vec![ErrorDiagnostic::new(summary, DiagnosticLevel::Summary).to_diagnostics_node()];
        if let Some(description) = description {
            parts.push(
                ErrorDiagnostic::new(description, DiagnosticLevel::Info).to_diagnostics_node(),
            );
            parts.push(DiagnosticsNode::property(
                &DiagnosticsProperty::new("The Navigator was", Some(self.navigator.clone()))
                    .style(DiagnosticsTreeStyle::ErrorProperty),
            ));
        }
        DiagnosticsNode::new("FlutterError", "FlutterError").with_properties(parts)
    }
}

impl fmt::Display for InitialRouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if cfg!(debug_assertions) {
            f.write_str(
                &self
                    .to_diagnostics_node()
                    .to_string_deep(DiagnosticLevel::Info),
            )
        } else {
            let (summary, description) = self.diagnostic_sections();
            f.write_str(summary)?;
            if let Some(description) = description {
                write!(
                    f,
                    "\n{description}\nThe Navigator was:\n  {}",
                    self.navigator.diagnostic_text()
                )?;
            }
            Ok(())
        }
    }
}

impl std::error::Error for InitialRouteError {}

#[derive(Clone, Default)]
pub struct RouteRegistry {
    builders: RouteBuilders,
    named_route_generator: Rc<RefCell<Option<RouteGenerator>>>,
    unknown_route_generator: Rc<RefCell<Option<RouteGenerator>>>,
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

    /// Sets the factory used only after a required named route was not
    /// generated. Speculative startup prefixes never use this fallback.
    pub fn set_on_unknown_route(
        &self,
        generator: impl Fn(&RouteSettings) -> Option<Route> + 'static,
    ) {
        *self.unknown_route_generator.borrow_mut() = Some(Rc::new(move |settings| {
            incular_core::hot_reload::call_with(&mut &generator, settings)
        }));
    }

    fn has_generator(&self) -> bool {
        self.named_route_generator.borrow().is_some() || !self.builders.borrow().is_empty()
    }

    fn resolve_navigation(
        &self,
        requested: &RouteSettings,
        explicit_settings: bool,
    ) -> Option<NamedPresentation> {
        requested.name_option()?;
        self.resolve_generated(requested, explicit_settings)
            .or_else(|| {
                if self.has_generator() {
                    self.resolve_unknown(requested)
                } else {
                    None
                }
            })
    }

    fn resolve_unknown(&self, requested: &RouteSettings) -> Option<NamedPresentation> {
        let generator = self.unknown_route_generator.borrow().clone()?;
        generator(requested).map(|route| NamedPresentation { route, key: None })
    }

    fn resolve_initial_root(
        &self,
        navigator: &Navigator,
    ) -> Result<NamedPresentation, InitialRouteError> {
        use InitialRouteErrorKind as Kind;
        let error = |kind| InitialRouteError::new(navigator, kind);
        let root = RouteSettings::new("/");
        if let Some(presentation) = self.resolve_generated(&root, true) {
            return Ok(presentation);
        }
        if !self.has_generator() {
            return Err(error(Kind::NoGenerator));
        }
        if self.unknown_route_generator.borrow().is_none() {
            return Err(error(Kind::GeneratorReturnedNone));
        }
        self.resolve_unknown(&root)
            .ok_or_else(|| error(Kind::UnknownRouteReturnedNone))
    }

    /// Installs the Flutter-style initial history for an empty navigator.
    /// Absolute paths request root and every slash-separated prefix. Missing
    /// intermediate routes are ignored; a missing destination discards all
    /// speculative prefixes and restarts from root.
    pub fn initialize_named_routes(
        &self,
        navigator: &Navigator,
        initial_route: &str,
    ) -> Result<InitialRouteReport, InitialRouteError> {
        let already_initialized =
            || InitialRouteError::new(navigator, InitialRouteErrorKind::AlreadyInitialized);
        if navigator.current().is_some() {
            return Err(already_initialized());
        }

        let mut prepared = Vec::new();
        let mut warning = None;
        if let Some(path) = initial_route
            .strip_prefix('/')
            .filter(|path| !path.is_empty())
        {
            prepared.extend(self.resolve_generated(&RouteSettings::new("/"), true));
            let mut prefix = String::new();
            let mut parts = path.split('/').peekable();
            while let Some(part) = parts.next() {
                prefix.push('/');
                prefix.push_str(part);
                match self.resolve_generated(&RouteSettings::new(&prefix), true) {
                    Some(route) => prepared.push(route),
                    None if parts.peek().is_none() => {
                        let missing = InitialRouteWarning {
                            requested: initial_route.to_owned(),
                        };
                        missing.report_if_debug();
                        prepared.clear();
                        warning = Some(missing);
                    }
                    None => {}
                }
            }
        } else if initial_route != "/" {
            prepared.extend(self.resolve_generated(&RouteSettings::new(initial_route), true));
        }
        if prepared.is_empty() {
            prepared.push(self.resolve_initial_root(navigator)?);
        }

        let routes = navigator
            .install_initial_routes(prepared.into_iter().map(|p| (p.route, p.key, None)))
            .ok_or_else(already_initialized)?;
        Ok(InitialRouteReport { routes, warning })
    }

    pub(crate) fn initial_restoration_recipe(&self, route: &Route) -> Option<RestorableRoute> {
        let id = RestorableRouteId::new(route.settings.name_option()?).ok()?;
        let clear_scope_on_pop = self
            .restorable_builders
            .borrow()
            .get(&id)?
            .clear_scope_on_pop;
        let mut recipe =
            RestorableRoute::new(id, Value::Null).with_registered_scope_cleanup(clear_scope_on_pop);
        if let Some(key) = route.settings.restoration_scope_key() {
            recipe = recipe.scope_key(key.clone());
        }
        Some(recipe)
    }

    fn resolve_generated(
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

    /// Pushes a registered replacement for the top route, using its normal
    /// entrance transition. The old route is omitted from the saved stack as
    /// soon as the replacement commits, even while its visual is retiring.
    /// Returns None if there is no route to replace.
    pub fn navigate_restorable_replacement(
        &self,
        navigator: &Navigator,
        route: RestorableRoute,
    ) -> Result<Option<RouteId>, RestorableNavigationError> {
        if navigator.current().is_none() {
            return Ok(None);
        }
        let (presentation, recipe) = self.build_restorable(route)?;
        Ok(navigator.push_replacement_registered_restorable(
            presentation.route,
            recipe,
            presentation.key,
        ))
    }

    /// Pops the active route and pushes a registered route, retaining the new
    /// recipe in the saved stack. Validation happens before the pop so bad
    /// arguments do not discard the current route. A vetoed pop does not push.
    pub fn pop_and_navigate_restorable(
        &self,
        navigator: &Navigator,
        route: RestorableRoute,
    ) -> Result<Option<RouteId>, RestorableNavigationError> {
        let (presentation, recipe) = self.build_restorable(route)?;
        Ok(navigator.pop_and_push_registered_restorable(
            presentation.route,
            recipe,
            presentation.key,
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

    /// Replaces the route immediately below a live anchor and persists the
    /// incoming recipe in that position, without moving the active route.
    /// A missing anchor or predecessor returns None without running the
    /// registered builder.
    pub fn replace_restorable_route_below(
        &self,
        navigator: &Navigator,
        anchor: RouteId,
        route: RestorableRoute,
    ) -> Result<Option<RouteId>, RestorableNavigationError> {
        let Some(old) = navigator.route_below(anchor) else {
            return Ok(None);
        };
        let (presentation, recipe) = self.build_restorable(route)?;
        Ok(navigator.replace_registered_restorable_below(
            anchor,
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

    pub(crate) fn restore_attached_page_routes(
        &self,
        navigator: &Navigator,
        leading: Option<&NavigatorSnapshot>,
        saved_pages: &[PageRestorationGroup],
    ) -> NavigationRestoreReport {
        let mut report = NavigationRestoreReport::default();
        let mut build = |recipes: &[RestorableRoute]| {
            let mut rebuilt = Vec::new();
            for (index, recipe) in recipes.iter().enumerate() {
                let Ok((presentation, recipe)) = self.build_restorable(recipe.clone()) else {
                    report.invalid_routes += recipes.len() - index;
                    break;
                };
                rebuilt.push((presentation.route, recipe, presentation.key));
            }
            rebuilt
        };
        let leading_routes = match leading {
            Some(snapshot) if snapshot.format_version == NAVIGATOR_SNAPSHOT_FORMAT_VERSION => {
                let len = match snapshot.active_route {
                    Some(index) if index < snapshot.routes.len() => index + 1,
                    None => snapshot.routes.len(),
                    _ => 0,
                };
                build(&snapshot.routes[..len])
            }
            _ => Vec::new(),
        };
        let live_pages: std::collections::HashSet<_> = navigator
            .page_restoration_groups()
            .into_iter()
            .map(|page| page.page)
            .collect();
        let mut groups = HashMap::new();
        for page in saved_pages {
            if live_pages.contains(&page.page) {
                groups
                    .entry(page.page.clone())
                    .or_insert_with(|| build(&page.routes));
            }
        }
        report.restored_routes = navigator.restore_page_attachments(leading_routes, groups);
        if let Some(snapshot) = leading {
            report.unsupported_format =
                snapshot.format_version != NAVIGATOR_SNAPSHOT_FORMAT_VERSION;
            if report.unsupported_format
                || snapshot
                    .active_route
                    .is_some_and(|index| index >= snapshot.routes.len())
            {
                report.invalid_routes += snapshot.routes.len();
            }
        }
        report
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
