use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};

use incular_core::{FlutterError, FlutterErrorDetails, RestorationKey, RestorationScope};

use crate::{
    InitialRouteError, InitialRouteErrorKind, NAVIGATOR_SNAPSHOT_FORMAT_VERSION,
    NavigationRestoreReport, Navigator, NavigatorSnapshot, Route, RouteRegistry,
    navigator::{RestorationListener, WeakNavigator},
    route_data::PageRestorationGroup,
};

fn stack_key() -> RestorationKey {
    RestorationKey::new("stack").expect("valid navigator storage key")
}

/// Connects a navigator to one persistent restoration scope.
///
/// Give each navigator a distinct scope from the application's restoration
/// root. Bind after registering its route factories and before mounting the
/// outlet. When there is no valid saved root, install the application's normal
/// initial route. Dropping the binding stops future writes but leaves the
/// saved snapshot available for the next mount.
#[must_use = "keep the binding alive for as long as the navigator should save"]
pub struct NavigatorRestoration {
    listener: Rc<RestorationListener>,
    navigator: WeakNavigator,
}

impl NavigatorRestoration {
    /// Recovers the saved stack and persists subsequent committed changes.
    ///
    /// Reconcile any app-owned declarative pages before binding; their
    /// saved imperative attachments are inserted below the next page.
    /// This supersedes any previous binding on the same navigator. The
    /// restoration scope's backing store controls when bytes are flushed.
    pub fn bind(
        navigator: &Navigator,
        registry: &RouteRegistry,
        scope: RestorationScope,
    ) -> (Self, NavigationRestoreReport) {
        let key = stack_key();
        let (saved, malformed) = match scope.get_json(&key) {
            Some(value) => match serde_json::from_value::<NavigatorSnapshot>(value) {
                Ok(snapshot) => (Some(snapshot), false),
                Err(_) => (None, true),
            },
            None => (None, false),
        };

        let pages_key = RestorationKey::new("page-routes").expect("valid page storage key");
        let (saved_pages, page_checkpoint, malformed_pages) = match scope.get_json(&pages_key) {
            Some(value) => match serde_json::from_value::<Vec<PageRestorationGroup>>(value) {
                Ok(groups) => (groups, true, false),
                Err(_) => (Vec::new(), false, true),
            },
            None => (Vec::new(), false, false),
        };
        let counter_key =
            RestorationKey::new("next-route-id").expect("valid navigator storage key");
        let saved_next = scope
            .get_json(&counter_key)
            .and_then(|value| value.as_u64())
            .unwrap_or_default();
        let live = navigator.restoration_snapshot();
        let min_next = saved
            .iter()
            .flat_map(|snapshot| &snapshot.routes)
            .chain(&live.routes)
            .chain(saved_pages.iter().flat_map(|page| &page.routes))
            .filter_map(|route| {
                route
                    .scope_key
                    .as_ref()?
                    .as_str()
                    .strip_prefix("r+")?
                    .parse::<u64>()
                    .ok()
            })
            .filter_map(|id| id.checked_add(1))
            .max()
            .unwrap_or_default();
        let next_id = Cell::new(saved_next.max(min_next));

        // Install a paused writer first, so rebuilding the live stack cannot
        // overwrite a previous binding or save intermediate startup routes.
        let previous = RefCell::new(None::<NavigatorSnapshot>);
        let previous_pages = RefCell::new(saved_pages.clone());
        let active = Rc::new(Cell::new(false));
        let listener: Rc<RestorationListener> = Rc::new({
            let scope = scope.clone();
            let active = active.clone();
            move |navigator| {
                if !active.get() {
                    return;
                }
                let mut next = next_id.get();
                let _ = navigator.assign_automatic_restoration_ids(&mut next);
                next_id.set(next);
                if scope
                    .get_json(&counter_key)
                    .and_then(|value| value.as_u64())
                    != Some(next)
                    && next != 0
                {
                    scope.set_json(&counter_key, next.into());
                }
                let page_routes = navigator.page_restoration_groups();
                let retired = {
                    let mut previous_pages = previous_pages.borrow_mut();
                    if *previous_pages == page_routes {
                        None
                    } else {
                        Some(std::mem::replace(&mut *previous_pages, page_routes.clone()))
                    }
                };
                if let Some(retired) = retired {
                    let remaining: HashSet<_> = page_routes.iter().map(|page| &page.page).collect();
                    let pages_scope =
                        scope.child(RestorationKey::new("pages").expect("valid page scope prefix"));
                    for old in retired {
                        if !remaining.contains(&old.page) {
                            let id =
                                RestorationKey::new(old.page.as_str()).expect("valid page scope");
                            pages_scope.child(id).clear();
                        }
                    }
                    if page_routes.is_empty() {
                        scope.remove(&pages_key);
                    } else {
                        scope.set_json(
                            &pages_key,
                            serde_json::to_value(page_routes)
                                .expect("page routes contain JSON data"),
                        );
                    }
                }
                let snapshot = navigator.restoration_snapshot();
                {
                    let mut previous = previous.borrow_mut();
                    if previous.as_ref() == Some(&snapshot) {
                        return;
                    }
                    *previous = Some(snapshot.clone());
                }
                let data = serde_json::to_value(&snapshot)
                    .expect("navigator snapshot contains only JSON data");
                scope.set_json(&key, data);
            }
        });

        navigator.set_restoration_listener(&listener, scope.clone());
        let report = if navigator.has_declarative_pages() {
            let history_checkpoint = saved.as_ref().is_some_and(|snapshot| {
                snapshot.format_version == NAVIGATOR_SNAPSHOT_FORMAT_VERSION
                    && snapshot
                        .active_route
                        .is_none_or(|index| index < snapshot.routes.len())
            });
            if page_checkpoint || history_checkpoint {
                registry.restore_attached_page_routes(navigator, saved.as_ref(), &saved_pages)
            } else if let Some(snapshot) = &saved {
                NavigationRestoreReport {
                    invalid_routes: snapshot.routes.len(),
                    unsupported_format: snapshot.format_version
                        != NAVIGATOR_SNAPSHOT_FORMAT_VERSION,
                    ..Default::default()
                }
            } else {
                NavigationRestoreReport::default()
            }
        } else {
            saved
                .as_ref()
                .map_or_else(NavigationRestoreReport::default, |saved| {
                    registry.restore_navigator(navigator, saved)
                })
        };
        scope.note_restoration_outcome(
            report.restored_routes as u64,
            report.invalid_routes as u64
                + u64::from(malformed || (report.unsupported_format && report.invalid_routes == 0))
                + u64::from(malformed_pages),
        );
        active.set(true);
        listener(navigator);
        navigator.refresh_restoration_ids();
        (
            Self {
                listener,
                navigator: navigator.downgrade(),
            },
            report,
        )
    }
    /// Binds an empty navigator whose first launch uses a custom initial
    /// route generator. Generated routes can restore only if their settings
    /// have names registered as restorable factories.
    ///
    /// A stored history is authoritative on later launches: the initial
    /// generator is not rerun to disguise an unrestorable stack. If nothing
    /// can be restored, returns and reports the helpful debug diagnostic.
    pub fn bind_with_generated_initial_routes(
        navigator: &Navigator,
        registry: &RouteRegistry,
        scope: RestorationScope,
        generate: impl FnOnce() -> Vec<Route>,
    ) -> Result<(Self, NavigationRestoreReport), InitialRouteError> {
        let occupied =
            || InitialRouteError::new(navigator, InitialRouteErrorKind::AlreadyInitialized);
        let unrestorable = || {
            let error = InitialRouteError::new(
                navigator,
                InitialRouteErrorKind::UnrestorableGeneratedInitialRoutes,
            );
            if cfg!(debug_assertions) {
                let (summary, description) = error.diagnostic_sections();
                let message = format!("{summary} {}", description.unwrap_or_default());
                FlutterError::report_error(&FlutterErrorDetails::assertion(message));
            }
            error
        };
        if navigator.current().is_some() {
            return Err(occupied());
        }
        if scope.get_json(&stack_key()).is_none() {
            let routes = generate();
            if routes.is_empty() {
                return Err(unrestorable());
            }
            let prepared = routes.into_iter().map(|route| {
                let recipe = registry.initial_restoration_recipe(&route);
                (route, None, recipe)
            });
            navigator
                .install_initial_routes(prepared)
                .ok_or_else(occupied)?;
        }
        let bound = Self::bind(navigator, registry, scope);
        if navigator.current().is_none() {
            bound.0.detach();
            return Err(unrestorable());
        }
        Ok(bound)
    }

    /// Disables the active scope without discarding the live stack or
    /// deleting its last saved checkpoint. A superseded binding is inert.
    pub fn detach(self) {
        if let Some(navigator) = self.navigator.upgrade() {
            navigator.detach_restoration_listener(&self.listener);
        }
    }
}
