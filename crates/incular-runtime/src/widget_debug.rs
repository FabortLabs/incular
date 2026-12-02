//! Per-view leak checks for widget debug settings.

use crate::Runtime;

bitflags::bitflags! {
    /// Widget-only debug flags currently checked by a runtime.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct WidgetDebugFlags: u8 {
        const PAINT_FOCUS_BOXES = 1 << 0;
        const TRACE_GLOBAL_KEY_LIFECYCLE = 1 << 1;
    }
}

/// A retained widget debug setting would still affect this view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct WidgetDebugFlagsEnabled<'a> {
    pub reason: &'a str,
    pub flags: WidgetDebugFlags,
}

impl Runtime {
    /// Checks the installed widget debug flags on this view only.
    ///
    /// # Errors
    /// In debug builds, returns the supplied reason and any active flags.
    /// Release builds and independent views do not contribute flags.
    pub fn try_assert_all_widget_vars_unset<'a>(
        &self,
        reason: &'a str,
    ) -> Result<(), WidgetDebugFlagsEnabled<'a>> {
        let mut flags = WidgetDebugFlags::empty();
        if cfg!(debug_assertions) {
            let tree = self.tree();
            flags.set(
                WidgetDebugFlags::PAINT_FOCUS_BOXES,
                tree.debug_paint_focus_boxes_enabled(),
            );
            flags.set(
                WidgetDebugFlags::TRACE_GLOBAL_KEY_LIFECYCLE,
                tree.global_key_lifecycle_tracing_enabled(),
            );
        }
        if flags.is_empty() {
            Ok(())
        } else {
            Err(WidgetDebugFlagsEnabled { reason, flags })
        }
    }

    /// Flutter-style leak assertion for the supported widget flags.
    ///
    /// # Panics
    /// Panics with the supplied reason if any checked debug flag is enabled.
    #[must_use]
    pub fn debug_assert_all_widget_vars_unset(&self, reason: &str) -> bool {
        debug_assert!(
            self.try_assert_all_widget_vars_unset(reason).is_ok(),
            "{reason}"
        );
        true
    }
}
