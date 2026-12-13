//! Retained observation of the effective Widgets locale.

use std::{cell::RefCell, rc::Rc};

use incular_config::{Locale, LocaleResolver};
use incular_core::{ChangeNotifier, ChangeNotifierSubscription};

/// Resolves supported locales against the host's ordered preferences.
/// Listeners and mounted readers are notified only when the effective locale
/// changes. Owners deliver host updates explicitly; there is no global
/// platform observer to register or clean up.
#[derive(Clone)]
pub struct LocalizationsResolver {
    state: Rc<RefCell<LocaleState>>,
    changed: ChangeNotifier,
}

struct LocaleState {
    supported: Vec<Locale>,
    preferred: Vec<Locale>,
    resolved: Locale,
}

impl LocalizationsResolver {
    #[must_use]
    pub fn new(supported: impl IntoIterator<Item = Locale>) -> Self {
        let supported: Vec<_> = supported.into_iter().collect();
        let resolved = effective_locale(&[], &supported);
        Self {
            state: Rc::new(RefCell::new(LocaleState {
                supported,
                preferred: Vec::new(),
                resolved,
            })),
            changed: ChangeNotifier::new(),
        }
    }

    /// Reads the effective locale and subscribes the current widget build.
    #[must_use]
    pub fn locale(&self) -> Locale {
        self.changed.track();
        self.state.borrow().resolved.clone()
    }

    /// Replaces the supported list and reports whether resolution changed.
    pub fn update(&self, supported: impl IntoIterator<Item = Locale>) -> bool {
        let supported = supported.into_iter().collect();
        self.resolve_after(|state| state.supported = supported)
    }

    /// Updates the ordered locale preferences supplied by the host view.
    pub fn set_platform_locales(&self, preferred: impl IntoIterator<Item = Locale>) -> bool {
        let preferred = preferred.into_iter().collect();
        self.resolve_after(|state| state.preferred = preferred)
    }

    pub fn add_listener(&self, callback: impl Fn() + 'static) -> ChangeNotifierSubscription {
        self.changed.add_listener(callback)
    }

    /// Stops observation for all handles of this resolver.
    pub fn dispose(&self) {
        self.changed.dispose();
    }

    fn resolve_after(&self, update: impl FnOnce(&mut LocaleState)) -> bool {
        let _ = self.changed.debug_assert_not_disposed();
        {
            let mut state = self.state.borrow_mut();
            update(&mut state);
            let resolved = effective_locale(&state.preferred, &state.supported);
            if state.resolved == resolved {
                return false;
            }
            state.resolved = resolved;
        }
        self.changed.notify_listeners();
        true
    }
}

fn effective_locale(preferred: &[Locale], supported: &[Locale]) -> Locale {
    LocaleResolver::resolve_basic(preferred, supported)
        .or_else(|| preferred.first().cloned())
        .unwrap_or_else(|| "en-US".parse().expect("valid Widgets fallback locale"))
}
