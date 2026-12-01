//! Effective application locale at the host-view boundary.

use std::{cell::RefCell, rc::Rc};

use incular_config::Locale;

/// The effective app locale of one host view, separate from the host's
/// input list of preferred locales. Clones share the view's publication.
/// The host may pull the latest change after a frame or a UI task.
#[derive(Clone, Debug, Default)]
pub struct ApplicationLocale(Rc<RefCell<State>>);

#[derive(Debug, Default)]
struct State {
    current: Option<Locale>,
    changed: bool,
}

impl ApplicationLocale {
    #[must_use]
    pub fn current(&self) -> Option<Locale> {
        self.0.borrow().current.clone()
    }

    /// Publishes a resolved application locale. Equal values are silent.
    #[doc(hidden)]
    pub fn publish(&self, locale: Locale) {
        let mut state = self.0.borrow_mut();
        if state.current.as_ref() != Some(&locale) {
            state.current = Some(locale);
            state.changed = true;
        }
    }

    /// Takes the latest changed locale without clearing the current value.
    pub fn take_update(&self) -> Option<Locale> {
        let mut state = self.0.borrow_mut();
        if std::mem::take(&mut state.changed) {
            state.current.clone()
        } else {
            None
        }
    }
}
