use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_core::{RestorationKey, RestorationScope};

use crate::{
    NavigationRestoreReport, Navigator, NavigatorSnapshot, RouteRegistry,
    navigator::{RestorationListener, WeakNavigator},
};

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
    /// This supersedes any previous binding on the same navigator. The
    /// restoration scope's backing store controls when bytes are flushed.
    pub fn bind(
        navigator: &Navigator,
        registry: &RouteRegistry,
        scope: RestorationScope,
    ) -> (Self, NavigationRestoreReport) {
        let key = RestorationKey::new("stack").expect("valid navigator storage key");
        let (saved, malformed) = match scope.get_json(&key) {
            Some(value) => match serde_json::from_value::<NavigatorSnapshot>(value) {
                Ok(snapshot) => (Some(snapshot), false),
                Err(_) => (None, true),
            },
            None => (None, false),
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
        let report = saved
            .as_ref()
            .map_or_else(NavigationRestoreReport::default, |saved| {
                registry.restore_navigator(navigator, saved)
            });
        scope.note_restoration_outcome(
            report.restored_routes as u64,
            report.invalid_routes as u64
                + u64::from(malformed || (report.unsupported_format && report.invalid_routes == 0)),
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
    /// Disables the active scope without discarding the live stack or
    /// deleting its last saved checkpoint. A superseded binding is inert.
    pub fn detach(self) {
        if let Some(navigator) = self.navigator.upgrade() {
            navigator.detach_restoration_listener(&self.listener);
        }
    }
}
