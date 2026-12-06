//! Application bootstrap and the `WidgetsApp` route/localization shell.
//!
//! `WidgetsApp` owns the policy that Flutter normally installs around the
//! root navigator: platform initial-route defaults, named-route expansion,
//! restoration, back dispatch, locale selection, directionality, media
//! metrics, and title updates.  The final hand-off to `incular-runtime` is an
//! explicit [`ApplicationBootstrapHost`] implementation so this crate keeps
//! its dependency direction intact.

use super::platform_route_provider::{HistoryCall, RouteHistoryTask, dispatch_history_calls};
use super::{
    BackButtonDispatcher, CheckedModeBanner, Directionality, ErrorWidget, Localizations,
    MediaQuery, MemoryRouteInformationProvider, NavigationNotification, NavigationNotificationKind,
    NavigationNotificationListener, NavigationNotificationSubscription, RouteInformation,
    RouteInformationParser, RouteInformationProvider, RouteInformationReportingType, Router,
    RouterConfig, RouterDelegate, RouterError, SizedBox, Title, TitleController, Widget,
    WindowChromeSink,
};
use incular_config::{
    ApplicationDefaults, Locale, LocaleResolver, LocalizationCatalog, RuntimeEnvironment, StackFit,
    TransparencyMode, WindowSizePolicy,
};
use incular_core::{
    Color, FlutterError, FlutterErrorDetails, KeyboardKey, Modifiers, NamedKey, RestorationKey,
    RestorationScope, Size, UniqueKey,
};
use incular_platform::{FlutterPlatformMessenger, RouteInformationUpdate, SystemNavigator};
use incular_scroll::ScrollController;
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::BTreeMap,
    fmt,
    rc::{Rc, Weak},
};

struct AppVisualOverride {
    enabled: Cell<bool>,
    changes: incular_core::reactivity::DependencySource,
}

impl AppVisualOverride {
    fn new(enabled: bool) -> Self {
        Self {
            enabled: Cell::new(enabled),
            changes: Default::default(),
        }
    }

    fn tracked(&self) -> bool {
        let _ = self.changes.track();
        self.enabled.get()
    }

    fn update(&self, enabled: bool) -> bool {
        if self.enabled.replace(enabled) == enabled {
            return false;
        }
        self.changes.notify();
        true
    }
}

thread_local! {
    static DEBUG_ALLOW_BANNER_OVERRIDE: AppVisualOverride = AppVisualOverride::new(true);
    static SHOW_PERFORMANCE_OVERLAY_OVERRIDE: AppVisualOverride = AppVisualOverride::new(false);
}

type HomeBuilder = Rc<dyn Fn() -> Widget>;
type RouteBuilder = Rc<dyn Fn() -> Widget>;
type GenerateRoute = Rc<dyn Fn(&RouteInformation) -> Option<Widget>>;
type GenerateInitialRoutes = Rc<dyn Fn(&str) -> Vec<AppRouteEntry>>;
type UnknownRoute = Rc<dyn Fn(&RouteInformation) -> Option<Widget>>;
type GeneratedTitle = Rc<dyn Fn(&Locale) -> String>;
type LocaleListResolver = Rc<dyn Fn(&[Locale], &[Locale]) -> Option<Locale>>;
type PreferredLocaleResolver = Rc<dyn Fn(Option<&Locale>, &[Locale]) -> Option<Locale>>;

/// The destination of an absolute startup path was not generated. The
/// root is used instead of any successfully generated partial paths.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "Could not navigate to initial route.\nThe requested route name was: \"{requested}\"\nThere was no corresponding route in the app, and therefore the initial route specified will be ignored and \"/\" will be used instead."
)]
pub struct InitialRouteWarning {
    pub requested: String,
}

impl InitialRouteWarning {
    /// Delivers the recoverable startup warning through the framework
    /// handler in debug builds, just as Flutter's assertion does.
    #[doc(hidden)]
    pub fn report_if_debug(&self) {
        if cfg!(debug_assertions) {
            FlutterError::report_error(&FlutterErrorDetails::new(self.to_string()));
        }
    }
}

/// Portable window options used by application bootstrap adapters.
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationBootstrapOptions {
    pub title: String,
    pub initial_size: Size,
    pub size_policy: WindowSizePolicy,
    pub resizable: bool,
    pub visible: bool,
    pub decorations: bool,
    pub transparency_mode: TransparencyMode,
    pub background_color: Color,
    pub maximized: bool,
}

impl Default for ApplicationBootstrapOptions {
    fn default() -> Self {
        let defaults = ApplicationDefaults::DEFAULT;
        Self {
            title: defaults.window_title.to_owned(),
            initial_size: defaults.initial_window_size,
            size_policy: defaults.window_size_policy,
            resizable: defaults.resizable,
            visible: defaults.visible,
            decorations: defaults.decorations,
            transparency_mode: defaults.transparency_mode,
            background_color: defaults.background_color,
            maximized: defaults.maximized,
        }
    }
}

/// Complete root specification passed to a runtime bootstrap adapter.
#[derive(Clone, Debug)]
pub struct ApplicationBootstrapSpec {
    pub options: ApplicationBootstrapOptions,
    pub environment: RuntimeEnvironment,
    pub root: Widget,
    pub restoration_scope_id: Option<String>,
}

/// Runtime-owned application creation boundary.
///
/// The runtime adapter should map [`ApplicationBootstrapOptions`] to
/// `incular-platform::WindowOptions`, install `root` in its first
/// `BuildContext`, and use `restoration_scope_id` when creating a restorable
/// application.  Keeping this trait here avoids a widgets/runtime dependency
/// cycle while making bootstrap behavior testable.
pub trait ApplicationBootstrapHost {
    type Handle;
    type Error;

    fn create_application(
        &self,
        specification: ApplicationBootstrapSpec,
    ) -> Result<Self::Handle, Self::Error>;
}

/// A route controller used by the navigator-shaped `WidgetsApp` constructor.
#[derive(Clone)]
pub struct WidgetsAppController {
    inner: Rc<RefCell<WidgetsAppState>>,
}

impl fmt::Debug for WidgetsAppController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.inner.borrow();
        formatter
            .debug_struct("WidgetsAppController")
            .field(
                "current_route",
                &state
                    .stack
                    .last()
                    .and_then(|entry| entry.information.as_ref()),
            )
            .field("stack_depth", &state.stack.len())
            .field("route_count", &state.routes.len())
            .finish()
    }
}

#[derive(Clone)]
struct AppRouteEntry {
    key: UniqueKey,
    information: Option<RouteInformation>,
    generated: Option<Widget>,
    named_widget: Rc<OnceCell<Widget>>,
    primary_scroll_controller: ScrollController,
    page_storage: crate::PageStorageBucket,
    back_scope: Rc<OnceCell<Rc<crate::NavigationBackButtonDispatcher>>>,
}

impl AppRouteEntry {
    fn new(information: Option<RouteInformation>, generated: Option<Widget>) -> Self {
        Self {
            key: UniqueKey::new(),
            information,
            generated,
            named_widget: Rc::default(),
            primary_scroll_controller: ScrollController::new(),
            page_storage: crate::PageStorageBucket::default(),
            back_scope: Rc::default(),
        }
    }

    fn named(information: RouteInformation) -> Self {
        Self::new(Some(information), None)
    }

    fn mounted_back_scope(
        &self,
        controller: &WidgetsAppController,
    ) -> Rc<crate::NavigationBackButtonDispatcher> {
        self.back_scope
            .get_or_init(|| {
                let owner = Rc::downgrade(&controller.inner);
                let key = self.key;
                Rc::new(crate::NavigationBackButtonDispatcher::for_mounted_route(
                    {
                        let owner = owner.clone();
                        move || {
                            owner.upgrade().is_some_and(|inner| {
                                inner
                                    .borrow()
                                    .stack
                                    .last()
                                    .is_some_and(|entry| entry.key == key)
                            })
                        }
                    },
                    move || {
                        let Some(inner) = owner.upgrade() else {
                            return crate::PopAttempt::unhandled();
                        };
                        let controller = WidgetsAppController { inner };
                        if controller.has_mounted_will_pop_callbacks() {
                            crate::PopAttempt::blocked()
                        } else if WidgetsAppController::pop_inner(&controller.inner) {
                            crate::PopAttempt::popped(None)
                        } else {
                            crate::PopAttempt::unhandled()
                        }
                    },
                ))
            })
            .clone()
    }

    fn mounted_widget(&self, controller: &WidgetsAppController) -> Widget {
        if let Some(widget) = &self.generated {
            return widget.clone();
        }
        self.named_widget
            .get_or_init(|| {
                let information = self
                    .information
                    .as_ref()
                    .expect("an entry without a widget has a route name");
                controller.build_route(information)
            })
            .clone()
    }
}

struct WidgetsAppState {
    provider: MemoryRouteInformationProvider,
    provider_subscription: Option<super::RouteInformationSubscription>,
    home: Option<HomeBuilder>,
    routes: BTreeMap<String, RouteBuilder>,
    generate_route: Option<GenerateRoute>,
    generate_initial_routes: Option<GenerateInitialRoutes>,
    unknown_route: Option<UnknownRoute>,
    initial_route: Option<String>,
    stack: Vec<AppRouteEntry>,
    initialized: bool,
    last_reported_location: Option<String>,
    revision: Rc<Cell<u64>>,
    listeners: Vec<Weak<dyn Fn(NavigationNotification)>>,
    restoration: Option<AppRestoration>,
}

impl WidgetsAppState {
    fn bump_revision(&self) {
        self.revision.set(
            self.revision
                .get()
                .checked_add(1)
                .expect("revision exhausted"),
        );
    }
}

#[derive(Clone)]
struct AppRestoration {
    scope: RestorationScope,
    key: RestorationKey,
}

impl WidgetsAppController {
    /// Creates a controller using the platform root route as its default.
    #[must_use]
    pub fn new() -> Self {
        Self::with_provider(MemoryRouteInformationProvider::root())
    }

    /// Creates a controller with a retained platform route provider.
    #[must_use]
    pub fn with_provider(provider: MemoryRouteInformationProvider) -> Self {
        let inner = Rc::new(RefCell::new(WidgetsAppState {
            provider: provider.clone(),
            provider_subscription: None,
            home: None,
            routes: BTreeMap::new(),
            generate_route: None,
            generate_initial_routes: None,
            unknown_route: None,
            initial_route: None,
            stack: Vec::new(),
            initialized: false,
            last_reported_location: None,
            revision: Rc::new(Cell::new(0)),
            listeners: Vec::new(),
            restoration: None,
        }));

        let weak = Rc::downgrade(&inner);
        let provider_subscription = provider.subscribe(Rc::new(move |information| {
            if let Some(inner) = weak.upgrade() {
                WidgetsAppController::receive_platform_route(&inner, information);
            }
        }));
        inner.borrow_mut().provider_subscription = Some(provider_subscription);
        Self { inner }
    }

    /// Gets the controller at the mounted navigator with this key. A key
    /// assigned elsewhere, or removed from the tree, returns no controller.
    #[must_use]
    pub fn for_navigator_key(
        tree: &crate::internal::WidgetTree,
        key: crate::GlobalKey,
    ) -> Option<Self> {
        let element = tree.element_with_key(&key.into())?;
        tree.own_environment_value::<Self>(element).cloned()
    }

    /// Returns the provider used for external deep-link updates.
    #[must_use]
    pub fn route_information_provider(&self) -> MemoryRouteInformationProvider {
        self.inner.borrow().provider.clone()
    }

    /// Installs a home builder for the `/` route.
    pub fn set_home(&self, builder: impl Fn() -> Widget + 'static) {
        self.inner.borrow_mut().home = Some(Rc::new(builder));
        self.invalidate_named_widgets(Some("/"));
    }

    /// Installs a fixed home widget while retaining its route state.
    pub fn set_home_widget(&self, widget: Widget) {
        self.set_home(move || widget.clone());
    }

    /// Removes the explicit home so the route table or generator handles `/`.
    pub fn clear_home(&self) {
        self.inner.borrow_mut().home = None;
        self.invalidate_named_widgets(Some("/"));
    }

    /// Registers or replaces one named route.
    pub fn register_route(
        &self,
        location: impl AsRef<str>,
        builder: impl Fn() -> Widget + 'static,
    ) {
        let path = route_path(location.as_ref());
        self.inner
            .borrow_mut()
            .routes
            .insert(path.clone(), Rc::new(builder));
        self.invalidate_named_widgets(Some(&path));
    }

    /// Alias matching Flutter's `routes` vocabulary.
    pub fn route(&self, location: impl AsRef<str>, builder: impl Fn() -> Widget + 'static) {
        self.register_route(location, builder);
    }

    /// Installs a route generator consulted after the table.
    pub fn on_generate_route(
        &self,
        builder: impl Fn(&RouteInformation) -> Option<Widget> + 'static,
    ) {
        self.inner.borrow_mut().generate_route = Some(Rc::new(builder));
        self.invalidate_named_widgets(None);
    }

    /// Replaces the named-route startup expansion with an ordered stack of
    /// already generated pages. The final page is active; Back reveals
    /// earlier pages. Later platform deep links still use named routing.
    pub fn on_generate_initial_routes(
        &self,
        builder: impl Fn(&str) -> Vec<(RouteInformation, Widget)> + 'static,
    ) {
        self.inner.borrow_mut().generate_initial_routes = Some(Rc::new(move |location| {
            builder(location)
                .into_iter()
                .map(|(information, widget)| AppRouteEntry::new(Some(information), Some(widget)))
                .collect()
        }));
        self.reset_initialization();
    }

    /// Installs the final unknown-route fallback.
    pub fn on_unknown_route(&self, builder: impl Fn(&RouteInformation) -> Widget + 'static) {
        self.on_unknown_route_optional(move |route| Some(builder(route)));
    }

    /// A nullable fallback supplied by a host or adapter. Declining a named
    /// route here yields a diagnostic instead of silently changing the stack.
    pub fn on_unknown_route_optional(
        &self,
        builder: impl Fn(&RouteInformation) -> Option<Widget> + 'static,
    ) {
        self.inner.borrow_mut().unknown_route = Some(Rc::new(builder));
        self.invalidate_named_widgets(None);
    }

    /// Sets Flutter's platform/deep-link initial route override.
    pub fn set_initial_route(&self, location: impl Into<String>) {
        self.inner.borrow_mut().initial_route = Some(location.into());
        self.reset_initialization();
    }

    /// Enables restoration of the route stack at a stable runtime scope/key.
    pub fn set_restoration_scope(&self, scope: RestorationScope, key: RestorationKey) {
        self.inner.borrow_mut().restoration = Some(AppRestoration { scope, key });
        self.reset_initialization();
    }

    /// Subscribes to route and back notifications.
    pub fn on_navigation_notification(
        &self,
        listener: impl Fn(NavigationNotification) + 'static,
    ) -> NavigationNotificationSubscription {
        let listener: NavigationNotificationListener = Rc::new(listener);
        self.inner
            .borrow_mut()
            .listeners
            .push(Rc::downgrade(&listener));
        NavigationNotificationSubscription {
            _listener: Some(listener),
        }
    }

    /// Returns the latest named route in the current stack. An unnamed entry
    /// does not supply route information of its own.
    #[must_use]
    pub fn current_route(&self) -> RouteInformation {
        Self::ensure_initialized(&self.inner);
        self.inner
            .borrow()
            .stack
            .iter()
            .rev()
            .find_map(|entry| entry.information.clone())
            .unwrap_or_default()
    }

    /// The actual top route name, or `None` for an unnamed route.
    #[must_use]
    pub fn current_route_name(&self) -> Option<String> {
        self.top_route_information()
            .map(|route| route.location().to_owned())
    }

    fn top_route_information(&self) -> Option<RouteInformation> {
        Self::ensure_initialized(&self.inner);
        self.inner
            .borrow()
            .stack
            .last()
            .and_then(|entry| entry.information.clone())
    }

    /// Returns the named route information in stack order. Unnamed entries
    /// still take part in back navigation but have no URL to return.
    #[must_use]
    pub fn route_stack(&self) -> Vec<RouteInformation> {
        Self::ensure_initialized(&self.inner);
        self.inner
            .borrow()
            .stack
            .iter()
            .filter_map(|entry| entry.information.clone())
            .collect()
    }

    /// Returns whether a system back request can pop this app controller.
    #[must_use]
    pub fn can_pop(&self) -> bool {
        Self::ensure_initialized(&self.inner);
        self.inner.borrow().stack.len() > 1
    }

    /// Pushes a route and reports it to the retained provider.
    pub fn push_route(&self, location: impl Into<RouteInformation>) -> Result<(), RouterError> {
        Self::ensure_initialized(&self.inner);
        Self::push_inner(&self.inner, location.into(), true)
    }

    /// Pushes a transient, unnamed route. It is mounted and can be popped,
    /// but it does not change host URL history or serialize into restoration.
    pub fn push_unnamed_route(&self, child: impl Into<Widget>) {
        Self::ensure_initialized(&self.inner);
        let entry = AppRouteEntry::new(None, Some(child.into()));
        {
            let mut state = self.inner.borrow_mut();
            state.stack.push(entry);
            state.bump_revision();
        }
        Self::notify(
            &self.inner,
            None,
            NavigationNotificationKind::RouteInformationChanged,
        );
    }

    /// Replaces the current route and reports it without growing the stack.
    pub fn replace_route(&self, location: impl Into<RouteInformation>) -> Result<(), RouterError> {
        Self::ensure_initialized(&self.inner);
        Self::replace_inner(&self.inner, location.into(), true)
    }

    /// Applies a platform route as a deep link, using Flutter's prefix-stack
    /// behavior and falling back to `/` when the final route is unavailable.
    pub fn set_route_information(
        &self,
        information: impl Into<RouteInformation>,
    ) -> Result<(), RouterError> {
        Self::ensure_initialized(&self.inner);
        Self::replace_stack(&self.inner, information.into(), true)
    }

    /// Dispatches a native system back event through the root dispatcher.
    #[must_use]
    pub fn dispatch_back(&self) -> bool {
        Self::ensure_initialized(&self.inner);
        self.has_mounted_will_pop_callbacks() || Self::pop_inner(&self.inner)
    }

    fn current_mounted_back_scope(
        &self,
    ) -> Option<(u64, Rc<crate::NavigationBackButtonDispatcher>)> {
        let state = self.inner.borrow();
        let route = state.stack.last()?;
        Some((route.key.id(), route.back_scope.get()?.clone()))
    }

    #[doc(hidden)]
    pub fn mounted_back_entry(&self) -> Option<u64> {
        self.inner.borrow().stack.last().map(|route| route.key.id())
    }

    #[doc(hidden)]
    #[must_use]
    pub fn has_mounted_will_pop_callbacks(&self) -> bool {
        self.current_mounted_back_scope()
            .is_some_and(|(_, scope)| scope.has_will_pop_callbacks())
    }

    #[doc(hidden)]
    pub fn owns_current_mounted_pop_scope(
        &self,
        scope: &Rc<crate::NavigationBackButtonDispatcher>,
    ) -> bool {
        self.current_mounted_back_scope()
            .is_some_and(|(_, current)| Rc::ptr_eq(&current, scope))
    }

    /// Dispatches Back while awaiting a legacy WillPopScope on the
    /// mounted named route, if present.
    pub async fn dispatch_back_async(&self) -> bool {
        Self::ensure_initialized(&self.inner);
        if let Some(decision) = self.begin_mounted_will_pop() {
            decision.await
        } else {
            self.dispatch_back()
        }
    }

    fn begin_mounted_will_pop(
        &self,
    ) -> Option<impl std::future::Future<Output = bool> + 'static + use<>> {
        let (key, scope) = self.current_mounted_back_scope()?;
        let owner = Rc::downgrade(&self.inner);
        let scope = Rc::downgrade(&scope);
        let callbacks = scope.upgrade()?.snapshot_will_pop()?;
        Some(async move {
            if !callbacks.await {
                return true;
            }
            let (Some(inner), Some(scope)) = (owner.upgrade(), scope.upgrade()) else {
                return true;
            };
            let same = inner
                .borrow()
                .stack
                .last()
                .is_some_and(|entry| entry.key.id() == key);
            if !same {
                return true;
            }
            if scope.has_blocking_pop_guard() {
                scope.notify_programmatic_pop(false, true, None);
                return true;
            }
            let popped = Self::pop_inner(&inner);
            if popped {
                scope.notify_programmatic_pop(true, false, None);
            }
            popped
        })
    }

    /// Builds the currently selected named-route subtree.
    #[must_use]
    pub fn build_current_widget(&self) -> Widget {
        Self::ensure_initialized(&self.inner);
        let entry = self.inner.borrow().stack.last().cloned();
        if let Some(entry) = entry {
            entry.generated.unwrap_or_else(|| {
                self.build_route(
                    entry
                        .information
                        .as_ref()
                        .expect("an entry without a widget has a route name"),
                )
            })
        } else {
            self.build_route(&RouteInformation::default())
        }
    }

    /// Builds a retained route widget whose local revision changes only when
    /// navigation state changes.
    #[must_use]
    pub fn into_widget(self) -> Widget {
        let revision = self.inner.borrow().revision.clone();
        let retained = self.clone();
        let body = Widget::stateful_builder(revision, move |_| {
            let information = retained.current_route();
            let data = WidgetsAppData {
                current_route: information,
                can_pop: retained.can_pop(),
                revision: retained.inner.borrow().revision.get(),
            };
            let mounted_revision = data.revision;
            let current_revision = retained.inner.borrow().revision.clone();
            let entries = retained.inner.borrow().stack.clone();
            let active = entries.len().checked_sub(1);
            let stack = crate::Stack::new(entries.iter().enumerate().map(|(index, entry)| {
                let current = Some(index) == active;
                let child = Widget::environment_scope(
                    crate::internal::TapRegionRouteCurrent(current),
                    Widget::shared_environment_scope(
                        entry.mounted_back_scope(&retained),
                        crate::PrimaryScrollController::new(
                            entry.primary_scroll_controller.clone(),
                            crate::PageStorage::with_bucket(
                                entry.page_storage.clone(),
                                entry.mounted_widget(&retained),
                            ),
                        )
                        .into(),
                    ),
                );
                Widget::from(
                    crate::Semantics::new(child)
                        .explicit_child_nodes(true)
                        .scopes_route(true),
                )
                .overlay_entry_visibility(current, false)
                .with_key(crate::tree::Key::WidgetsAppEntry(entry.key.id()))
            }))
            .fit(StackFit::Passthrough);
            crate::internal::RouteInputFence::new(move || {
                current_revision.get() == mounted_revision
            })
            .wrap(Widget::environment_scope(data, stack.into()))
        });
        // Ordinary Back is a mounted view action. Expose this controller
        // at its actual branch instead of making every constructed
        // controller a thread-wide platform observer.
        Widget::shared_environment_scope(Rc::new(self), body)
    }

    /// Alias for [`Self::into_widget`].
    #[must_use]
    pub fn widget(self) -> Widget {
        self.into_widget()
    }

    fn build_route(&self, information: &RouteInformation) -> Widget {
        self.widget_for(information).unwrap_or_else(|| {
            ErrorWidget::with_message(format!("No route found for {}", information.location()))
                .into()
        })
    }

    fn widget_for(&self, information: &RouteInformation) -> Option<Widget> {
        let path = route_path(information.location());
        let (home, route, generator, unknown) = {
            let state = self.inner.borrow();
            (
                state.home.clone(),
                state.routes.get(&path).cloned(),
                state.generate_route.clone(),
                state.unknown_route.clone(),
            )
        };
        if path == "/"
            && let Some(home) = home
        {
            return Some(home());
        }
        if let Some(route) = route {
            return Some(route());
        }
        generator
            .and_then(|generator| generator(information))
            .or_else(|| unknown.and_then(|unknown| unknown(information)))
    }

    /// Resolves a route once at admission. Named table builders remain
    /// lazy, while callback-generated content belongs to its stack entry.
    fn resolve_entry(
        inner: &Rc<RefCell<WidgetsAppState>>,
        information: RouteInformation,
        use_unknown: bool,
    ) -> Option<AppRouteEntry> {
        let path = route_path(information.location());
        let (generator, unknown) = {
            let state = inner.borrow();
            if (path == "/" && state.home.is_some()) || state.routes.contains_key(&path) {
                return Some(AppRouteEntry::named(information));
            }
            (
                state.generate_route.clone(),
                use_unknown.then(|| state.unknown_route.clone()).flatten(),
            )
        };
        let widget = generator
            .and_then(|generator| generator(&information))
            .or_else(|| unknown.and_then(|unknown| unknown(&information)))?;
        Some(AppRouteEntry::new(Some(information), Some(widget)))
    }

    fn ensure_initialized(inner: &Rc<RefCell<WidgetsAppState>>) {
        if inner.borrow().initialized {
            return;
        }
        let (restoration, provider, initial_route, generate_initial_routes) = {
            let state = inner.borrow();
            (
                state.restoration.clone(),
                state.provider.clone(),
                state.initial_route.clone(),
                state.generate_initial_routes.clone(),
            )
        };
        let platform_initial = provider.value();
        // Named routing uses normalized route information. A custom initial
        // generator instead receives the app's original route name verbatim.
        let custom_name = if platform_initial.location() == "/" {
            initial_route.as_deref().unwrap_or("/")
        } else {
            platform_initial.location()
        };
        let requested_initial = custom_name.to_owned();
        let custom =
            generate_initial_routes.map_or_else(Vec::new, |generate| generate(custom_name));
        let target = if platform_initial.location() == "/" {
            initial_route.map_or(platform_initial, RouteInformation::new)
        } else {
            // A non-root platform route is an explicit launch/deep link.
            platform_initial
        };
        if let Some(restoration) = restoration
            && let Some(value) = restoration.scope.get_json(&restoration.key)
            && let Some(array) = value.as_array()
        {
            let restored = array
                .iter()
                .filter_map(|value| RouteInformation::from_json(value).ok())
                .collect::<Vec<_>>();
            if !restored.is_empty() {
                // Restore the generated prefix by position, not by route name:
                // two startup pages may deliberately have identical names.
                let mut custom = custom.into_iter();
                let mut still_initial = true;
                let mut state = inner.borrow_mut();
                state.stack = restored
                    .into_iter()
                    .map(|information| {
                        if still_initial {
                            if let Some(entry) = custom.next()
                                && entry.information.as_ref() == Some(&information)
                            {
                                return entry;
                            }
                            still_initial = false;
                        }
                        AppRouteEntry::named(information)
                    })
                    .collect();
                state.last_reported_location = state
                    .stack
                    .last()
                    .and_then(|entry| entry.information.as_ref())
                    .map(|route| route.location().to_owned());
                state.initialized = true;
                state.bump_revision();
                return;
            }
        }
        let (stack, warning) = if custom.is_empty() {
            Self::initial_stack(inner, target, Some(&requested_initial))
        } else {
            (custom, None)
        };
        {
            let mut state = inner.borrow_mut();
            state.stack = stack;
            state.last_reported_location = state
                .stack
                .last()
                .and_then(|entry| entry.information.as_ref())
                .map(|route| route.location().to_owned());
            state.initialized = true;
            state.bump_revision();
        }
        Self::persist(inner);
        if let Some(warning) = warning {
            warning.report_if_debug();
        }
    }

    fn initial_stack(
        inner: &Rc<RefCell<WidgetsAppState>>,
        target: RouteInformation,
        startup_request: Option<&str>,
    ) -> (Vec<AppRouteEntry>, Option<InitialRouteWarning>) {
        let path = route_path(target.location());
        if path == "/" {
            return (
                vec![
                    Self::resolve_entry(inner, target.clone(), true)
                        .unwrap_or_else(|| AppRouteEntry::named(target)),
                ],
                None,
            );
        }
        let root = RouteInformation::new("/");
        let prefixes = route_prefixes(&path);
        let mut stack = Vec::with_capacity(prefixes.len() + 1);
        // Factory invocation order is observable even before any route is
        // shown: request root, then intermediate prefixes, then the leaf.
        if let Some(entry) = Self::resolve_entry(inner, root.clone(), false) {
            stack.push(entry);
        }
        for prefix in prefixes.into_iter().filter(|prefix| *prefix != path) {
            if let Some(entry) = Self::resolve_entry(inner, RouteInformation::new(prefix), false) {
                stack.push(entry);
            }
        }
        let warning = if let Some(entry) = Self::resolve_entry(inner, target, false) {
            stack.push(entry);
            None
        } else {
            // Do not publish any partial stack. As in Flutter, fallback
            // asks for a fresh root after discarding the partial pages.
            stack.clear();
            stack.push(
                Self::resolve_entry(inner, root.clone(), true)
                    .unwrap_or_else(|| AppRouteEntry::named(root)),
            );
            startup_request
                .filter(|name| name.starts_with('/') && name.len() > 1)
                .map(|name| InitialRouteWarning {
                    requested: name.to_owned(),
                })
        };
        (stack, warning)
    }

    fn receive_platform_route(inner: &Rc<RefCell<WidgetsAppState>>, information: RouteInformation) {
        if !inner.borrow().initialized {
            return;
        }
        let _ = Self::replace_stack(inner, information, true);
    }

    fn resolve_named_navigation(
        inner: &Rc<RefCell<WidgetsAppState>>,
        information: &RouteInformation,
    ) -> Result<AppRouteEntry, RouterError> {
        let had_fallback = inner.borrow().unknown_route.is_some();
        Self::resolve_entry(inner, information.clone(), true)
            .ok_or_else(|| named_route_diagnostic(information, had_fallback))
    }

    fn push_inner(
        inner: &Rc<RefCell<WidgetsAppState>>,
        information: RouteInformation,
        platform: bool,
    ) -> Result<(), RouterError> {
        let entry = Self::resolve_named_navigation(inner, &information)?;
        {
            let mut state = inner.borrow_mut();
            state.stack.push(entry);
            state.bump_revision();
        }
        if platform {
            Self::report_named(
                inner,
                information.clone(),
                RouteInformationReportingType::Navigate,
            );
        }
        Self::persist(inner);
        Self::notify(
            inner,
            Some(information),
            NavigationNotificationKind::RouteInformationChanged,
        );
        Ok(())
    }

    fn replace_inner(
        inner: &Rc<RefCell<WidgetsAppState>>,
        information: RouteInformation,
        platform: bool,
    ) -> Result<(), RouterError> {
        let entry = Self::resolve_named_navigation(inner, &information)?;
        {
            let mut state = inner.borrow_mut();
            if let Some(last) = state.stack.last_mut() {
                *last = entry;
            } else {
                state.stack.push(entry);
            }
            state.bump_revision();
        }
        if platform {
            Self::report_named(
                inner,
                information.clone(),
                RouteInformationReportingType::Neglect,
            );
        }
        Self::persist(inner);
        Self::notify(
            inner,
            Some(information),
            NavigationNotificationKind::RouteInformationChanged,
        );
        Ok(())
    }

    fn replace_stack(
        inner: &Rc<RefCell<WidgetsAppState>>,
        information: RouteInformation,
        platform: bool,
    ) -> Result<(), RouterError> {
        let (stack, _) = Self::initial_stack(inner, information.clone(), None);
        {
            let mut state = inner.borrow_mut();
            state.stack = stack;
            state.bump_revision();
        }
        let current = inner
            .borrow()
            .stack
            .last()
            .and_then(|entry| entry.information.clone());
        if platform {
            // Preserve the provider's explicit deep-link request; history
            // tracks the actually resolved top route, which may be a fallback.
            Self::report_named(inner, information, RouteInformationReportingType::Neglect);
            inner.borrow_mut().last_reported_location =
                current.as_ref().map(|route| route.location().to_owned());
        }
        Self::persist(inner);
        Self::notify(
            inner,
            current,
            NavigationNotificationKind::RouteInformationChanged,
        );
        Ok(())
    }

    fn report_named(
        inner: &Rc<RefCell<WidgetsAppState>>,
        information: RouteInformation,
        reporting: RouteInformationReportingType,
    ) {
        let provider = {
            let mut state = inner.borrow_mut();
            state.last_reported_location = Some(information.location().to_owned());
            state.provider.clone()
        };
        let _ = provider.router_reports_new_route_information(information, reporting);
    }

    fn pop_inner(inner: &Rc<RefCell<WidgetsAppState>>) -> bool {
        let (revealed, report, popped_named) = {
            let mut state = inner.borrow_mut();
            if state.stack.len() <= 1 {
                return false;
            }
            let popped = state.stack.pop().expect("a nonroot entry exists");
            state.bump_revision();
            let revealed = state
                .stack
                .last()
                .and_then(|entry| entry.information.clone());
            let popped_named = popped.information.is_some();
            let report = revealed.as_ref().is_some_and(|route| {
                popped_named || state.last_reported_location.as_deref() != Some(route.location())
            });
            (revealed, report, popped_named)
        };
        if report && let Some(route) = &revealed {
            Self::report_named(inner, route.clone(), RouteInformationReportingType::Neglect);
        }
        if popped_named {
            Self::persist(inner);
        }
        Self::notify(inner, revealed, NavigationNotificationKind::BackHandled);
        true
    }

    fn persist(inner: &Rc<RefCell<WidgetsAppState>>) {
        let state = inner.borrow();
        let Some(restoration) = state.restoration.clone() else {
            return;
        };
        let value = state
            .stack
            .iter()
            .filter_map(|entry| entry.information.as_ref().map(RouteInformation::to_json))
            .collect::<Vec<_>>();
        // Release the borrow first: `set_json` can re-enter the controller.
        drop(state);
        restoration.scope.set_json(&restoration.key, value.into());
    }

    fn notify(
        inner: &Rc<RefCell<WidgetsAppState>>,
        information: Option<RouteInformation>,
        kind: NavigationNotificationKind,
    ) {
        let (listeners, can_pop) = {
            let mut state = inner.borrow_mut();
            state
                .listeners
                .retain(|listener| listener.strong_count() > 0);
            (
                state
                    .listeners
                    .iter()
                    .filter_map(Weak::upgrade)
                    .collect::<Vec<_>>(),
                state.stack.len() > 1,
            )
        };
        let notification = NavigationNotification {
            kind,
            route_information: information,
            can_handle_pop: can_pop,
            error: None,
        };
        for listener in listeners {
            listener(notification.clone());
        }
    }

    fn invalidate_named_widgets(&self, path: Option<&str>) {
        let mut state = self.inner.borrow_mut();
        for entry in &mut state.stack {
            if entry.generated.is_none()
                && entry.information.as_ref().is_some_and(|route| {
                    path.is_none_or(|path| route_path(route.location()) == path)
                })
            {
                entry.named_widget = Rc::default();
            }
        }
        state.bump_revision();
    }

    fn invalidate(&self) {
        self.inner.borrow().bump_revision();
    }

    fn reset_initialization(&self) {
        {
            let mut state = self.inner.borrow_mut();
            state.initialized = false;
            state.stack.clear();
        }
        self.invalidate();
    }
}

impl Default for WidgetsAppController {
    fn default() -> Self {
        Self::new()
    }
}

/// Ambient app-shell route state.
#[derive(Clone, Debug, PartialEq)]
pub struct WidgetsAppData {
    pub current_route: RouteInformation,
    pub can_pop: bool,
    pub revision: u64,
}

fn default_app_shortcuts() -> Rc<incular_gestures::ErasedShortcutScope> {
    let mut bindings = crate::Shortcuts::<crate::ActivateIntent>::typed();
    let mut bind = |key| {
        bindings.bind_activator(
            crate::SingleActivator::new(key, Modifiers::empty()),
            crate::ActivateIntent,
        );
    };
    bind(KeyboardKey::Character(" ".to_owned()));
    if !cfg!(target_arch = "wasm32") {
        // The portable logical Enter covers the main and keypad positions.
        bind(KeyboardKey::Named(NamedKey::Enter));
    }
    if !cfg!(any(
        target_arch = "wasm32",
        target_os = "ios",
        target_os = "macos"
    )) {
        bind(KeyboardKey::Named(NamedKey::Select));
        bindings.bind_activator(
            incular_gestures::ShortcutActivator::platform_logical(
                incular_core::LogicalKeyboardKey::GAME_BUTTON_A,
                Modifiers::empty(),
            ),
            crate::ActivateIntent,
        );
    }
    let mut dismiss = crate::Shortcuts::<crate::DismissIntent>::typed();
    dismiss.bind_activator(
        crate::SingleActivator::new(KeyboardKey::Named(NamedKey::Escape), Modifiers::empty()),
        crate::DismissIntent,
    );
    incular_gestures::ErasedShortcutScope::from_shortcut_sets(bindings, dismiss)
}

fn default_noop_action_scopes(child: Widget) -> Widget {
    use crate::{
        ActionScope, Actions, DoNothingAction, DoNothingAndStopPropagationIntent, DoNothingIntent,
    };

    thread_local! {
        static CONSUME: Rc<Actions<DoNothingIntent>> = {
            let mut actions = Actions::typed();
            actions.register_action(DoNothingAction::default().bind(DoNothingIntent));
            Rc::new(actions)
        };
        static PASS_TO_HOST: Rc<Actions<DoNothingAndStopPropagationIntent>> = {
            let mut actions = Actions::typed();
            actions.register_action(DoNothingAction::new(false).bind(DoNothingAndStopPropagationIntent));
            Rc::new(actions)
        };
    }

    let child = PASS_TO_HOST.with(|actions| ActionScope::new(actions.clone(), child));
    CONSUME
        .with(|actions| ActionScope::new(actions.clone(), child))
        .into()
}

/// Inputs for constructing an app router from independently supplied objects.
///
/// A validated config and separate router inputs are mutually exclusive.
/// Programs already holding a typed [`Router`] can use [`WidgetsApp::router`].
pub struct WidgetsAppRouterOptions<T> {
    pub router_config: Option<RouterConfig<T>>,
    pub route_information_provider: Option<Rc<dyn RouteInformationProvider>>,
    pub route_information_parser: Option<Rc<dyn RouteInformationParser<T>>>,
    pub router_delegate: Option<Rc<dyn RouterDelegate<T>>>,
    pub back_button_dispatcher: Option<BackButtonDispatcher>,
}

impl<T> Default for WidgetsAppRouterOptions<T> {
    fn default() -> Self {
        Self {
            router_config: None,
            route_information_provider: None,
            route_information_parser: None,
            router_delegate: None,
            back_button_dispatcher: None,
        }
    }
}

type SingleEntryHistoryReporter = Rc<dyn Fn(bool, RouteInformation)>;

#[derive(Clone)]
struct SingleEntryHistory {
    key: UniqueKey,
    report: SingleEntryHistoryReporter,
}

struct MountedSingleEntryHistory(RefCell<Option<NavigationNotificationSubscription>>);

impl crate::tree::RetainedState for MountedSingleEntryHistory {
    const DISPOSE_ON_UNMOUNT: bool = true;

    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {}

    fn dispose(&self) {
        self.0.borrow_mut().take();
    }
}

impl SingleEntryHistory {
    fn wrap(&self, controller: WidgetsAppController, child: Widget) -> Widget {
        let report = self.report.clone();
        Widget::mount_scoped_builder(
            move |_| {
                let initial_route = controller.current_route();
                let last_name = RefCell::new(initial_route.location().to_owned());
                let subscription = controller.on_navigation_notification({
                    let report = report.clone();
                    let controller = controller.clone();
                    move |event| {
                        if event.route_information.is_none() {
                            return;
                        }
                        // An earlier observer may already have navigated again
                        // while the outer notification was still dispatching.
                        let Some(route) = controller.top_route_information() else {
                            return;
                        };
                        if *last_name.borrow() != route.location() {
                            last_name.replace(route.location().to_owned());
                            report(false, route);
                        }
                    }
                });
                report(true, initial_route);
                MountedSingleEntryHistory(RefCell::new(Some(subscription)))
            },
            move |_, _| child.clone(),
        )
        .with_key(self.key)
    }
}

/// Application-level localization selection and root-widget policy.
#[derive(Clone)]
pub struct WidgetsApp {
    controller: WidgetsAppController,
    navigator_key: Option<crate::GlobalKey>,
    environment: Option<RuntimeEnvironment>,
    title: Option<String>,
    generated_title: Option<GeneratedTitle>,
    title_controller: TitleController,
    title_sink: Option<Rc<dyn WindowChromeSink>>,
    color: Color,
    supported_locales: Vec<Locale>,
    locale_list_resolver: Option<LocaleListResolver>,
    preferred_locale_resolver: Option<PreferredLocaleResolver>,
    catalog: Option<Rc<dyn LocalizationCatalog>>,
    builder: Option<Rc<dyn Fn(Widget) -> Widget>>,
    router_root: Option<Widget>,
    single_entry_history: Option<SingleEntryHistory>,
    shortcuts: Rc<incular_gestures::ErasedShortcutScope>,
    actions: Option<Rc<incular_gestures::ErasedActionScope>>,
    show_checked_mode_banner: bool,
    show_performance_overlay: bool,
    restoration_scope_id: Option<String>,
}

impl fmt::Debug for WidgetsApp {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WidgetsApp")
            .field("title", &self.title)
            .field("supported_locales", &self.supported_locales)
            .field("has_catalog", &self.catalog.is_some())
            .field("has_router_root", &self.router_root.is_some())
            .finish()
    }
}

impl WidgetsApp {
    /// Creates the navigator-shaped app with Flutter's stable bootstrap
    /// defaults and a home widget at `/`.
    #[must_use]
    pub fn new(home: impl Into<Widget>) -> Self {
        let controller = WidgetsAppController::new();
        controller.set_home_widget(home.into());
        Self {
            controller,
            navigator_key: None,
            environment: None,
            title: None,
            generated_title: None,
            title_controller: TitleController::new("", Color::BLACK),
            title_sink: None,
            color: Color::BLACK,
            supported_locales: default_supported_locales(),
            locale_list_resolver: None,
            preferred_locale_resolver: None,
            catalog: None,
            builder: None,
            router_root: None,
            single_entry_history: None,
            shortcuts: default_app_shortcuts(),
            actions: None,
            show_checked_mode_banner: true,
            show_performance_overlay: false,
            restoration_scope_id: None,
        }
    }

    /// Creates an app shell whose root is supplied by a [`Router`].
    #[must_use]
    pub fn router<T: 'static>(router: Router<T>) -> Self {
        let mut app = Self::new(SizedBox::shrink());
        app.router_root = Some(router.into_app_widget());
        app
    }

    /// Connects this app's mounted named routes to a host navigation channel.
    /// The navigator chooses single-entry history once and reports top route
    /// name changes without forwarding route arguments as history state.
    /// A Router supplies its own history provider; this option ignores it.
    #[must_use]
    pub fn with_platform_route_history<M>(
        mut self,
        messenger: M,
        schedule: impl Fn(RouteHistoryTask) + 'static,
        on_error: impl Fn(RouterError) + 'static,
    ) -> Self
    where
        M: FlutterPlatformMessenger + Clone + 'static,
        M::Error: fmt::Display,
    {
        let on_error = Rc::new(on_error);
        self.single_entry_history = Some(SingleEntryHistory {
            key: UniqueKey::new(),
            report: Rc::new(move |first, route| {
                let mut route_channel = SystemNavigator::new(messenger.clone());
                let route_call: HistoryCall = Box::pin(async move {
                    route_channel
                        .route_information_updated(route.uri(), RouteInformationUpdate::default())
                        .await
                        .map_err(|error| RouterError::Provider(error.to_string()))
                });
                let on_error = on_error.clone();
                if first {
                    let mut mode_channel = SystemNavigator::new(messenger.clone());
                    let mode_call: HistoryCall = Box::pin(async move {
                        mode_channel
                            .select_single_entry_history()
                            .await
                            .map_err(|error| RouterError::Provider(error.to_string()))
                    });
                    dispatch_history_calls([mode_call, route_call], &schedule, move |error| {
                        on_error(error);
                    });
                } else {
                    dispatch_history_calls([route_call], &schedule, move |error| on_error(error));
                }
            }),
        });
        self
    }

    /// Validates independently supplied router inputs before mounting anything.
    pub fn try_router<T: 'static>(
        options: WidgetsAppRouterOptions<T>,
    ) -> Result<Self, RouterError> {
        let WidgetsAppRouterOptions {
            router_config,
            route_information_provider,
            route_information_parser,
            router_delegate,
            back_button_dispatcher,
        } = options;
        if let Some(config) = router_config {
            if route_information_provider.is_some()
                || route_information_parser.is_some()
                || router_delegate.is_some()
                || back_button_dispatcher.is_some()
            {
                return Err(RouterError::InvalidConfiguration(
                    "If the routerConfig is provided, all the other router delegates must not be provided".into(),
                ));
            }
            return Ok(Self::router(Router::from_config(config)));
        }
        let delegate = router_delegate.ok_or_else(|| {
            RouterError::InvalidConfiguration(
                "Either one of routerDelegate or routerConfig must be provided".into(),
            )
        })?;
        if route_information_provider.is_some() && route_information_parser.is_none() {
            return Err(RouterError::InvalidConfiguration(
                "If routeInformationProvider is provided, routeInformationParser must also be provided".into(),
            ));
        }
        let provider = route_information_provider.or_else(|| {
            route_information_parser.as_ref().map(|_| {
                Rc::new(MemoryRouteInformationProvider::root()) as Rc<dyn RouteInformationProvider>
            })
        });
        let mut config =
            RouterConfig::try_from_parts(delegate, provider, route_information_parser)?;
        if let Some(dispatcher) = back_button_dispatcher {
            config = config.with_back_button_dispatcher(dispatcher);
        }
        Ok(Self::router(Router::from_parts(config, false)))
    }

    /// Creates an empty app whose route table can be filled incrementally.
    #[must_use]
    pub fn empty() -> Self {
        Self::new(SizedBox::shrink())
    }

    #[must_use]
    pub fn controller(&self) -> WidgetsAppController {
        self.controller.clone()
    }

    /// Assigns a global identity to the mounted named-route navigator.
    /// Pass None to unpublish it. This does not key a Router-based app or
    /// change ownership of an explicitly retained native controller.
    #[must_use]
    pub fn navigator_key(mut self, key: impl Into<Option<crate::GlobalKey>>) -> Self {
        self.navigator_key = key.into();
        self
    }

    /// Replaces the app's home route.
    #[must_use]
    pub fn home(self, home: impl Into<Widget>) -> Self {
        self.controller.set_home_widget(home.into());
        self
    }

    /// Adds one named route to the app.
    #[must_use]
    pub fn route(self, location: impl AsRef<str>, builder: impl Fn() -> Widget + 'static) -> Self {
        self.controller.register_route(location, builder);
        self
    }

    /// Adds a fixed named route widget.
    #[must_use]
    pub fn route_widget(self, location: impl AsRef<str>, widget: Widget) -> Self {
        self.controller
            .register_route(location, move || widget.clone());
        self
    }

    #[must_use]
    pub fn initial_route(self, location: impl Into<String>) -> Self {
        self.controller.set_initial_route(location);
        self
    }

    /// Provides an initial stack instead of expanding the startup path.
    #[must_use]
    pub fn on_generate_initial_routes(
        self,
        builder: impl Fn(&str) -> Vec<(RouteInformation, Widget)> + 'static,
    ) -> Self {
        self.controller.on_generate_initial_routes(builder);
        self
    }

    #[must_use]
    pub fn on_generate_route(
        self,
        builder: impl Fn(&RouteInformation) -> Option<Widget> + 'static,
    ) -> Self {
        self.controller.on_generate_route(builder);
        self
    }

    #[must_use]
    pub fn on_unknown_route(self, builder: impl Fn(&RouteInformation) -> Widget + 'static) -> Self {
        self.controller.on_unknown_route(builder);
        self
    }

    /// Registers a final named-route callback that can return no widget.
    /// A failed admission reports why the fallback could not build a route.
    #[must_use]
    pub fn on_unknown_route_optional(
        self,
        builder: impl Fn(&RouteInformation) -> Option<Widget> + 'static,
    ) -> Self {
        self.controller.on_unknown_route_optional(builder);
        self
    }

    /// Sets the app title used unless `on_generate_title` is supplied.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        let title = title.into();
        let _ = self.title_controller.set_title(title.clone());
        self.title = Some(title);
        self
    }

    /// Generates a locale-dependent title on every root rebuild.
    #[must_use]
    pub fn on_generate_title(mut self, builder: impl Fn(&Locale) -> String + 'static) -> Self {
        self.generated_title = Some(Rc::new(builder));
        self
    }

    #[must_use]
    pub fn title_controller(mut self, controller: TitleController) -> Self {
        self.title_controller = controller;
        self
    }

    #[must_use]
    pub fn title_sink(mut self, sink: Rc<dyn WindowChromeSink>) -> Self {
        self.title_sink = Some(sink);
        self
    }

    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        let _ = self.title_controller.set_color(opaque_title_color(color));
        self
    }

    /// Sets an explicit environment rather than following the retained view.
    #[must_use]
    pub fn environment(mut self, environment: RuntimeEnvironment) -> Self {
        self.environment = Some(environment.normalized());
        self
    }

    #[must_use]
    pub fn supported_locales(mut self, locales: impl IntoIterator<Item = Locale>) -> Self {
        self.supported_locales = locales.into_iter().collect();
        self
    }

    /// Lets the app choose from the ordered view locale preferences.
    /// Returning None falls back to the single-locale callback and then
    /// the default locale matching rules.
    #[must_use]
    pub fn locale_list_resolution_callback(
        mut self,
        callback: impl Fn(&[Locale], &[Locale]) -> Option<Locale> + 'static,
    ) -> Self {
        self.locale_list_resolver = Some(Rc::new(callback));
        self
    }

    /// Resolves the view's first preferred locale when the list callback
    /// did not select an application locale.
    #[must_use]
    pub fn locale_resolution_callback(
        mut self,
        callback: impl Fn(Option<&Locale>, &[Locale]) -> Option<Locale> + 'static,
    ) -> Self {
        self.preferred_locale_resolver = Some(Rc::new(callback));
        self
    }

    #[must_use]
    pub fn localization_catalog(mut self, catalog: impl LocalizationCatalog + 'static) -> Self {
        self.catalog = Some(Rc::new(catalog));
        self
    }

    /// Accepts an already type-erased application catalog.
    #[must_use]
    pub fn shared_localization_catalog(mut self, catalog: Rc<dyn LocalizationCatalog>) -> Self {
        self.catalog = Some(catalog);
        self
    }

    /// Wraps the selected root just inside the app shell.
    #[must_use]
    pub fn builder(mut self, builder: impl Fn(Widget) -> Widget + 'static) -> Self {
        self.builder = Some(Rc::new(builder));
        self
    }

    /// Uses an independently built router root, equivalent to
    /// `WidgetsApp.router` in Flutter.
    #[must_use]
    pub fn router_widget(mut self, router: impl Into<Widget>) -> Self {
        self.router_root = Some(router.into());
        self
    }

    /// Enables a non-interactive performance overlay at the top of this app.
    #[must_use]
    pub fn show_performance_overlay(mut self, show: bool) -> Self {
        self.show_performance_overlay = show;
        self
    }

    /// Whether the performance overlay is overridden on this UI thread
    /// even when the individual WidgetsApp does not request one.
    #[must_use]
    pub fn show_performance_overlay_override() -> bool {
        SHOW_PERFORMANCE_OVERLAY_OVERRIDE.with(|setting| setting.enabled.get())
    }

    /// Sets the app-wide overlay override for subsequent builds, without
    /// scheduling a rebuild by itself.
    pub fn set_show_performance_overlay_override(show: bool) {
        SHOW_PERFORMANCE_OVERLAY_OVERRIDE.with(|setting| setting.enabled.set(show));
    }

    /// Applies the performance override to running apps on this UI thread.
    /// Like Flutter's native service toggle, a repeated value is a no-op.
    /// Apps that explicitly request an overlay do not need another frame.
    pub fn update_show_performance_overlay_override(show: bool) -> bool {
        SHOW_PERFORMANCE_OVERLAY_OVERRIDE.with(|setting| setting.update(show))
    }

    /// Whether checked-mode banners may be included by WidgetsApp on this
    /// UI thread. Like Flutter's debug override, it defaults to true.
    #[must_use]
    pub fn debug_allow_banner_override() -> bool {
        DEBUG_ALLOW_BANNER_OVERRIDE.with(|setting| setting.enabled.get())
    }

    /// Controls whether subsequently built WidgetsApp roots include the
    /// debug banner. It does not affect directly constructed banners or
    /// schedule a rebuild of an existing root.
    pub fn set_debug_allow_banner_override(allow: bool) {
        DEBUG_ALLOW_BANNER_OVERRIDE.with(|setting| setting.enabled.set(allow));
    }

    /// Updates the debug banner on mounted WidgetsApps without rebuilding
    /// their body. Apps that opt out and directly mounted banners ignore it.
    pub fn update_debug_allow_banner_override(allow: bool) -> bool {
        DEBUG_ALLOW_BANNER_OVERRIDE.with(|setting| setting.update(allow))
    }

    #[must_use]
    pub fn checked_mode_banner(mut self, enabled: bool) -> Self {
        self.show_checked_mode_banner = enabled;
        self
    }

    #[must_use]
    pub fn restoration_scope_id(mut self, id: impl Into<String>) -> Self {
        self.restoration_scope_id = Some(id.into());
        self
    }

    /// Replaces the app's default shortcut bindings. Descendant scopes still
    /// have precedence.
    #[must_use]
    pub fn shortcuts<C: crate::CommandId>(mut self, shortcuts: Rc<crate::Shortcuts<C>>) -> Self {
        self.shortcuts = shortcuts.erased_scope();
        self
    }

    /// Supplies the app-level action implementations for its shortcuts.
    #[must_use]
    pub fn actions<C: crate::CommandId>(mut self, actions: Rc<crate::Actions<C>>) -> Self {
        self.actions = Some(incular_gestures::ErasedActionScope::from_actions(actions));
        self
    }

    /// Builds the complete root with an explicit runtime environment.
    #[must_use]
    pub fn build_with_environment(&self, environment: RuntimeEnvironment) -> Widget {
        self.build_with_media_query(environment, false, cfg!(target_arch = "wasm32"), None)
    }

    fn resolve_title(&self, locale: Option<&Locale>) -> String {
        locale
            .and_then(|locale| self.generated_title.as_ref().map(|builder| builder(locale)))
            .unwrap_or_else(|| self.title.clone().unwrap_or_default())
    }

    fn build_with_media_query(
        &self,
        environment: RuntimeEnvironment,
        follow_runtime: bool,
        is_web: bool,
        prepared_title: Option<(Option<Locale>, String)>,
    ) -> Widget {
        let environment = environment.normalized();
        let chosen = self
            .locale_list_resolver
            .as_ref()
            .and_then(|callback| callback(&environment.locales, &self.supported_locales))
            .or_else(|| {
                self.preferred_locale_resolver
                    .as_ref()
                    .and_then(|callback| {
                        callback(environment.primary_locale(), &self.supported_locales)
                    })
            });
        if let Some(locale) = chosen.as_ref()
            && cfg!(debug_assertions)
            && !self.supports_resolved_locale(locale)
        {
            self.report_unsupported_locale(locale);
        }
        let locale = chosen.or_else(|| resolve_app_locale(&environment, &self.supported_locales));
        // An omitted title belongs to the browser host. A caller's explicit
        // title (including an empty string) or generated title still mounts.
        let title = (!is_web || self.has_authored_title()).then(|| {
            let title = match prepared_title {
                Some((prepared_locale, title)) if locale == prepared_locale => title,
                _ => self.resolve_title(locale.as_ref()),
            };
            let _ = self
                .title_controller
                .set(&title, opaque_title_color(self.color));
            title
        });
        let routing = self.router_root.clone().unwrap_or_else(|| {
            let child = self.controller.clone().into_widget();
            let child = match self.navigator_key {
                Some(key) => child.with_key(key),
                None => child,
            };
            if let Some(history) = &self.single_entry_history {
                history.wrap(self.controller.clone(), child)
            } else {
                child
            }
        });
        let scope = Widget::from(crate::FocusScope::new(routing).debug_label("Navigator Scope"))
            .with_navigation_scope_autofocus();
        let mut child = if let Some(builder) = &self.builder {
            builder(scope)
        } else {
            scope
        };
        // Flutter keeps these passive shortcut handlers in the focus tree,
        // but their unfocusable annotations merge into the same semantics
        // node as Navigator Scope. Do not add a second node for the registrar.
        child = crate::ShortcutRegistrar::new(child)
            .include_semantics(false)
            .into();
        if let Some(actions) = &self.actions {
            child = crate::ActionScope::from_erased(actions.clone(), child).into();
        } else {
            child = default_noop_action_scopes(child);
            child = Widget::environment_scope(crate::RequestFocusAction, child);
        }
        child = crate::ShortcutScope::from_erased(self.shortcuts.clone(), child)
            .debug_label("<Default WidgetsApp Shortcuts>")
            // Without a caller builder, the navigation scope always supplies
            // the node for this passive annotation. A builder may discard it.
            .include_semantics(self.builder.is_some())
            .into();
        if let Some(catalog) = self.catalog.as_ref()
            && let Some(locale) = locale.clone()
        {
            child = Localizations::with_shared_catalog(locale, catalog.clone(), child)
                .application_level(true)
                .into();
        }
        let direction = locale
            .as_ref()
            .map_or(environment.text_direction, LocaleResolver::text_direction);
        child = crate::WidgetsLocalizations::for_app(locale, self.catalog.clone()).wrap(child);
        let overlay_requested = self.show_performance_overlay;
        let banner_requested = cfg!(debug_assertions) && self.show_checked_mode_banner;
        child = crate::Builder::new(move |_| {
            let show = overlay_requested
                || SHOW_PERFORMANCE_OVERLAY_OVERRIDE.with(AppVisualOverride::tracked);
            let banner =
                banner_requested && DEBUG_ALLOW_BANNER_OVERRIDE.with(AppVisualOverride::tracked);
            // The body remains in the same slot across a debug toggle;
            // it keeps its focus, constraints, and mounted local state.
            let mut children = Vec::with_capacity(1 + usize::from(show) + usize::from(banner));
            children.push(child.clone());
            if show {
                children.push(
                    crate::Positioned::new(crate::utilities::HostPerformanceOverlay::widget())
                        .top(0.)
                        .left(0.)
                        .right(0.)
                        .into(),
                );
            }
            if banner {
                let ribbon = CheckedModeBanner::new(SizedBox::expand());
                children.push(crate::Positioned::fill(crate::IgnorePointer::new(ribbon)).into());
            }
            crate::Stack::new(children)
                .fit(StackFit::Passthrough)
                .clip_behavior(incular_config::Clip::None)
                .into()
        })
        .into();
        child = Directionality::new(direction, child).into();
        child = if follow_runtime {
            MediaQuery::from_runtime_view(child)
        } else {
            MediaQuery::new(environment, child).into()
        };
        if let Some(title) = title {
            let title = Title::simple(title, child).with_controller(self.title_controller.clone());
            child = if let Some(sink) = self.title_sink.clone() {
                title.with_sink(sink)
            } else {
                title
            }
            .into_widget();
        }
        crate::SharedAppData::new(child).into()
    }

    fn supports_resolved_locale(&self, locale: &Locale) -> bool {
        let supports = |locales: &[Locale]| {
            locales.iter().any(|supported| {
                supported.id.language == locale.id.language
                    && supported
                        .id
                        .script
                        .is_none_or(|script| Some(script) == locale.id.script)
            })
        };
        self.catalog
            .as_ref()
            .is_none_or(|catalog| supports(catalog.supported_locales()))
    }

    fn report_unsupported_locale(&self, locale: &Locale) {
        use incular_core::{DiagnosticLevel, ErrorDiagnostic};

        let display = |locale: &Locale| locale.id.to_string().replace('-', "_");
        let locale = display(locale);
        let supported = self
            .supported_locales
            .iter()
            .map(display)
            .collect::<Vec<_>>()
            .join(", ");
        FlutterError::report_error(
            &FlutterErrorDetails::new(format!(
                "Warning: This application's locale, {locale}, is not supported by all of its localization delegates."
            ))
            .library("widgets")
            .information_collector(move || vec![
                ErrorDiagnostic::new(
                    format!("An application localization catalog that supports the {locale} locale was not found."),
                    DiagnosticLevel::Info,
                ),
                ErrorDiagnostic::new(
                    format!("The declared supported locales for this app are: {supported}"),
                    DiagnosticLevel::Hint,
                ),
            ]),
        );
    }

    fn has_authored_title(&self) -> bool {
        self.title.is_some() || self.generated_title.is_some()
    }

    fn build_view_root(
        &self,
        initial: RuntimeEnvironment,
        follow_runtime: bool,
        is_web: bool,
        bootstrap: bool,
    ) -> Widget {
        let custom_resolver =
            self.locale_list_resolver.is_some() || self.preferred_locale_resolver.is_some();
        // A single supported locale cannot change through the basic
        // resolver, so ordinary single-locale applications stay static.
        let changes_default_locale = self.supported_locales.len() != 1;
        if follow_runtime
            && (custom_resolver || self.generated_title.is_some() || changes_default_locale)
        {
            let app = self.clone();
            let cache_by_locale = !custom_resolver && self.generated_title.is_none();
            // The window needs an initial title before mounting. Use that
            // generated value once if the first view resolves the same locale.
            // Custom locale resolvers have always run only on the live view.
            let prerender_title =
                bootstrap && !custom_resolver && (!is_web || self.has_authored_title());
            let prepared = prerender_title.then(|| {
                let locale = resolve_app_locale(&initial, &self.supported_locales);
                let title = self.resolve_title(locale.as_ref());
                let _ = self
                    .title_controller
                    .set(&title, opaque_title_color(self.color));
                (locale, title)
            });
            return Widget::mount_scoped_builder(
                move |_| LiveAppView {
                    prepared_title: RefCell::new(prepared.clone()),
                    ordinary_view: RefCell::new(None),
                },
                move |state, context| {
                    let mut environment = initial.clone();
                    // Only locale prefs invalidate this shell. A surrounding
                    // MediaQuery or host text scale is not a locale change.
                    environment.locales = context.locales();
                    let prepared = state.prepared_title.borrow_mut().take();
                    if cache_by_locale {
                        let resolved = resolve_app_locale(&environment, &app.supported_locales);
                        if let Some((previous, widget)) = state.ordinary_view.borrow().as_ref()
                            && *previous == resolved
                        {
                            return widget.clone();
                        }
                        let widget =
                            app.build_with_media_query(environment, true, is_web, prepared);
                        state
                            .ordinary_view
                            .replace(Some((resolved, widget.clone())));
                        widget
                    } else {
                        app.build_with_media_query(environment, true, is_web, prepared)
                    }
                },
            );
        }
        self.build_with_media_query(initial, follow_runtime, is_web, None)
    }

    /// Builds with the retained view's live media data, or with the explicit
    /// snapshot supplied through [`Self::environment`].
    #[must_use]
    pub fn into_widget(self) -> Widget {
        self.build_view_root(
            self.environment.clone().unwrap_or_default(),
            self.environment.is_none(),
            cfg!(target_arch = "wasm32"),
            false,
        )
    }

    /// Alias for [`Self::into_widget`].
    #[must_use]
    pub fn widget(self) -> Widget {
        self.into_widget()
    }

    /// Produces the spec consumed by a runtime bootstrap adapter.
    #[must_use]
    pub fn bootstrap_spec(&self) -> ApplicationBootstrapSpec {
        self.bootstrap_spec_for_platform(cfg!(target_arch = "wasm32"))
    }

    fn bootstrap_spec_for_platform(&self, is_web: bool) -> ApplicationBootstrapSpec {
        let mut environment = self.environment.clone().unwrap_or_default().normalized();
        let options = ApplicationBootstrapOptions::default();
        if environment.viewport == Size::ZERO {
            environment.viewport = options.initial_size;
        }
        let root = self.build_view_root(
            environment.clone(),
            self.environment.is_none(),
            is_web,
            true,
        );
        let title = if self.has_authored_title() {
            self.title_controller.title()
        } else if is_web {
            // The web bootstrap leaves an existing document title alone when
            // given an empty window title. Native windows keep their default.
            String::new()
        } else {
            options.title
        };
        let options = ApplicationBootstrapOptions { title, ..options };
        ApplicationBootstrapSpec {
            options,
            environment: environment.normalized(),
            root,
            restoration_scope_id: self.restoration_scope_id.clone(),
        }
    }

    /// Hands the root and real bootstrap defaults to a runtime-owned host.
    pub fn bootstrap<H: ApplicationBootstrapHost>(&self, host: &H) -> Result<H::Handle, H::Error> {
        host.create_application(self.bootstrap_spec())
    }
}

struct LiveAppView {
    prepared_title: RefCell<Option<(Option<Locale>, String)>>,
    ordinary_view: RefCell<Option<(Option<Locale>, Widget)>>,
}

impl crate::tree::RetainedState for LiveAppView {
    fn rebind_revision(&self, _revision: Rc<Cell<u64>>) {
        self.prepared_title.borrow_mut().take();
        self.ordinary_view.borrow_mut().take();
    }
}

impl From<WidgetsApp> for Widget {
    fn from(value: WidgetsApp) -> Self {
        value.into_widget()
    }
}

fn named_route_diagnostic(information: &RouteInformation, had_fallback: bool) -> RouterError {
    let arguments = information
        .state()
        .map_or_else(|| "null".to_owned(), ToString::to_string);
    let settings = format!("RouteSettings({:?}, {arguments})", information.location());
    let message = if had_fallback {
        format!(
            "The onUnknownRoute callback returned null.\nWhen the _WidgetsAppState requested the route {settings} from its onUnknownRoute callback, the callback returned null. Such callbacks must never return null."
        )
    } else {
        format!(
            "Could not find a generator for route {settings} in the _WidgetsAppState.\n{}",
            concat!(
                "Make sure your root app widget has provided a way to generate this route.\n",
                "Generators for routes are searched for in the following order:\n",
                " 1. For the \"/\" route, the \"home\" property, if non-null, is used.\n",
                " 2. Otherwise, the \"routes\" table is used, if it has an entry for the route.\n",
                " 3. Otherwise, onGenerateRoute is called. It should return a non-null value for any valid route not handled by \"home\" and \"routes\".\n",
                " 4. Finally if all else fails onUnknownRoute is called.\n",
                "Unfortunately, onUnknownRoute was not set.",
            )
        )
    };
    RouterError::RouteGeneration(FlutterError::new(message))
}

fn route_path(location: &str) -> String {
    let normalized = super::normalize_route_location(location);
    let query_start = normalized
        .char_indices()
        .find(|(_, character)| matches!(character, '?' | '#'))
        .map(|(index, _)| index);
    match query_start {
        Some(index) => normalized[..index].to_owned(),
        None => normalized,
    }
}

fn route_prefixes(path: &str) -> Vec<String> {
    let mut prefix = String::new();
    path.split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            prefix.push('/');
            prefix.push_str(segment);
            prefix.clone()
        })
        .collect()
}

/// Flutter's `WidgetsApp.supportedLocales` default: `[Locale('en', 'US')]`.
fn default_supported_locales() -> Vec<Locale> {
    vec!["en-US".parse::<Locale>().expect("en-US is a valid locale")]
}

/// Flutter passes `color.withOpacity(1.0)` to `Title`, so the title color is
/// always opaque.
const fn opaque_title_color(color: Color) -> Color {
    Color {
        alpha: u8::MAX,
        ..color
    }
}

fn resolve_app_locale(environment: &RuntimeEnvironment, supported: &[Locale]) -> Option<Locale> {
    if supported.is_empty() {
        return environment.primary_locale().cloned();
    }
    LocaleResolver::resolve_basic(&environment.locales, supported)
}

#[cfg(test)]
mod app_title_presence {
    use super::*;
    use crate::{TitleData, internal::WidgetTree};
    use incular_config::Constraints;

    #[derive(Default)]
    struct Sink(RefCell<Vec<TitleData>>);

    impl WindowChromeSink for Sink {
        fn set_title(&self, _title: &str) -> bool {
            unreachable!("the test sink receives complete metadata")
        }

        fn set_application_switcher_description(
            &self,
            current: &TitleData,
            _previous: Option<&TitleData>,
        ) {
            self.0.borrow_mut().push(current.clone());
        }
    }

    fn mount(root: Widget) -> WidgetTree {
        let mut tree = WidgetTree::new();
        tree.mount(root).unwrap();
        tree.layout(Constraints::tight(Size::new(100., 60.)))
            .unwrap();
        tree
    }

    #[test]
    fn an_omitted_title_mounts_natively_but_never_publishes_on_web() {
        let color = Color::rgba(18, 52, 86, 128);
        let opaque = Color::rgba(18, 52, 86, 255);
        let native = Rc::new(Sink::default());
        let native_spec = WidgetsApp::empty()
            .builder(|_| crate::Placeholder::new().into())
            .color(color)
            .title_sink(native.clone())
            .bootstrap_spec_for_platform(false);
        assert_eq!(
            native_spec.options.title,
            ApplicationDefaults::DEFAULT.window_title
        );
        assert!(
            mount(native_spec.root)
                .evaluate_application_title()
                .is_none()
        );
        assert_eq!(
            *native.0.borrow(),
            [TitleData {
                title: String::new(),
                color: opaque,
            }]
        );

        let web = Rc::new(Sink::default());
        let host = TitleController::new("Host owns this title", Color::WHITE);
        let original_revision = host.revision();
        let web_spec = WidgetsApp::empty()
            .builder(|_| crate::Placeholder::new().into())
            .color(color)
            .title_controller(host.clone())
            .title_sink(web.clone())
            .bootstrap_spec_for_platform(true);
        assert!(
            web_spec.options.title.is_empty(),
            "do not seed the browser title"
        );
        assert!(mount(web_spec.root).evaluate_application_title().is_some());
        assert!(web.0.borrow().is_empty());
        assert_eq!(host.revision(), original_revision);
        assert_eq!(host.title(), "Host owns this title");
    }

    #[test]
    fn explicit_empty_and_generated_titles_still_mount_on_web() {
        for (app, expected) in [
            (WidgetsApp::empty().title(""), ""),
            (WidgetsApp::empty().title("Explicit"), "Explicit"),
            (
                WidgetsApp::empty()
                    .title("Fallback")
                    .on_generate_title(|locale| format!("Locale {locale}")),
                "Locale en-US",
            ),
        ] {
            let sink = Rc::new(Sink::default());
            let spec = app
                .title_sink(sink.clone())
                .bootstrap_spec_for_platform(true);
            assert_eq!(spec.options.title, expected);
            assert!(mount(spec.root).evaluate_application_title().is_none());
            assert_eq!(sink.0.borrow().len(), 1);
            assert_eq!(sink.0.borrow()[0].title, expected);
        }
    }
}
