use std::{cell::RefCell, rc::Rc};

use incular_core::{RestorationKey, RestorationScope};

use crate::{
    NavigationRestoreReport, Navigator, NavigatorSnapshot, RouteRegistry,
    navigator::RestorationListener,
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
    _listener: Rc<RestorationListener>,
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

        // Install a paused writer first, so rebuilding the live stack cannot
        // overwrite a previous binding or save intermediate startup routes.
        let previous = RefCell::new(None::<NavigatorSnapshot>);
        let active = Rc::new(std::cell::Cell::new(false));
        let listener: Rc<RestorationListener> = Rc::new({
            let scope = scope.clone();
            let active = active.clone();
            move |navigator| {
                if !active.get() {
                    return;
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

        navigator.set_restoration_listener(&listener);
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
        (
            Self {
                _listener: listener,
            },
            report,
        )
    }
}
