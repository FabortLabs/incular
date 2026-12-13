//! Retained brightness for an interactive widget preview.

use std::{cell::Cell, rc::Rc};

use incular_config::Brightness;
use incular_core::ValueNotifier;

/// Owns a single preview's descriptor default and current brightness.
/// The same notifier drives the controls, inherited MediaQuery and theme.
#[derive(Clone)]
pub struct PreviewBrightness {
    configured: Rc<Cell<Option<Brightness>>>,
    current: ValueNotifier<Brightness>,
}

impl PreviewBrightness {
    #[must_use]
    pub fn new(configured: Option<Brightness>, platform: Brightness) -> Self {
        Self {
            configured: Rc::new(Cell::new(configured)),
            current: ValueNotifier::new(configured.unwrap_or(platform)),
        }
    }

    #[must_use]
    pub fn notifier(&self) -> ValueNotifier<Brightness> {
        self.current.clone()
    }

    /// Reconciles a reloaded descriptor against the effective platform
    /// default. Keep a manually selected mode when it differs from the
    /// previous default; otherwise adopt the new descriptor or fallback.
    pub fn update_configuration(&self, configured: Option<Brightness>, platform: Brightness) {
        let previous = self.configured.replace(configured);
        if (previous.is_some() || configured.is_some())
            && self.current.value() == previous.unwrap_or(platform)
        {
            self.current.set_value(configured.unwrap_or(platform));
        }
    }
}
