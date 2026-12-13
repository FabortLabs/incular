//! Per-view leak checks for rendering debug settings.

use crate::Runtime;

bitflags::bitflags! {
    /// Enabled Flutter-compatible rendering flags checked by a runtime.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct RenderDebugFlags: u8 {
        const PAINT_SIZE = 1 << 0;
        const PAINT_BASELINES = 1 << 1;
        const DISABLE_CLIP_LAYERS = 1 << 2;
        const DISABLE_PHYSICAL_SHAPE_LAYERS = 1 << 3;
        const DISABLE_OPACITY_LAYERS = 1 << 4;
        const PROFILE_LAYOUTS = 1 << 5;
    }
}

/// A runtime still has rendering debug flags enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct RenderDebugFlagsEnabled<'a> {
    pub reason: &'a str,
    pub flags: RenderDebugFlags,
}

impl Runtime {
    /// Checks the installed Flutter-compatible rendering flags on this view.
    ///
    /// Other views and Incular-specific diagnostics are not included.
    /// In release, rendering debug flags are always off.
    ///
    /// # Errors
    /// Returns the exact supplied reason and all currently enabled flags.
    pub fn try_assert_all_render_vars_unset<'a>(
        &self,
        reason: &'a str,
    ) -> Result<(), RenderDebugFlagsEnabled<'a>> {
        let mut flags = RenderDebugFlags::empty();
        flags.set(
            RenderDebugFlags::PAINT_SIZE,
            self.debug_paint_size_enabled(),
        );
        flags.set(
            RenderDebugFlags::PAINT_BASELINES,
            self.debug_paint_baselines_enabled(),
        );
        flags.set(
            RenderDebugFlags::DISABLE_CLIP_LAYERS,
            self.debug_disable_clip_layers(),
        );
        flags.set(
            RenderDebugFlags::DISABLE_PHYSICAL_SHAPE_LAYERS,
            self.debug_disable_physical_shape_layers(),
        );
        flags.set(
            RenderDebugFlags::DISABLE_OPACITY_LAYERS,
            self.debug_disable_opacity_layers(),
        );
        flags.set(
            RenderDebugFlags::PROFILE_LAYOUTS,
            self.debug_profile_layouts_enabled(),
        );
        if flags.is_empty() {
            Ok(())
        } else {
            Err(RenderDebugFlagsEnabled { reason, flags })
        }
    }

    /// Flutter-style leak assertion for supported rendering debug flags.
    ///
    /// # Panics
    /// Panics with the supplied reason when any checked debug flag is enabled.
    #[must_use]
    pub fn debug_assert_all_render_vars_unset(&self, reason: &str) -> bool {
        debug_assert!(
            self.try_assert_all_render_vars_unset(reason).is_ok(),
            "{reason}"
        );
        true
    }
}
