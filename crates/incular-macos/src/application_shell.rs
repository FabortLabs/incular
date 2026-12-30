//! AppKit application-shell integration.

use incular_desktop::{NativeTrays, ShellEventRegistration, ShellEventSink};
use incular_platform::{
    ApplicationShellError, ApplicationShellFeature, CapabilitySupport, NativeWindowSystem,
    PlatformCapabilities,
};
use incular_runtime::{NativeApplicationShellOperation, NativeApplicationShellRequest};
use objc2_foundation::{MainThreadMarker, NSString};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Default)]
pub(crate) struct MacosApplicationShell {
    inner: Rc<MacosApplicationShellInner>,
}

// Field order is drop order: the event sink is released after native resources.
#[derive(Default)]
struct MacosApplicationShellInner {
    trays: NativeTrays,
    events: RefCell<Option<ShellEventRegistration>>,
}

impl MacosApplicationShell {
    pub(crate) fn refine_capabilities(
        &self,
        system: NativeWindowSystem,
        capabilities: &mut PlatformCapabilities,
    ) {
        let shell_supported = system == NativeWindowSystem::AppKit;
        let support = CapabilitySupport::from_supported(shell_supported);
        let unsupported = CapabilitySupport::Unsupported;
        let services = &mut capabilities.application_services;
        services.tray_or_status_item = support;
        services.taskbar_progress = unsupported;
        services.application_badge = support;
        services.taskbar_overlay_icon = unsupported;
    }

    pub(crate) fn start_watch(&self, sink: ShellEventSink) {
        *self.inner.events.borrow_mut() = Some(ShellEventRegistration::install(sink));
    }

    pub(crate) fn apply(
        &self,
        system: NativeWindowSystem,
        request: NativeApplicationShellRequest,
        _target_window: Option<&winit::window::Window>,
    ) -> Result<(), ApplicationShellError> {
        if system != NativeWindowSystem::AppKit {
            return Err(ApplicationShellError::Unsupported(
                request.operation.required_feature(),
            ));
        }
        let trays = &self.inner.trays;
        match request.operation {
            NativeApplicationShellOperation::CreateTray {
                id,
                presentation,
                menu,
            } => trays.create(id, &presentation, &menu),
            NativeApplicationShellOperation::UpdateTray {
                id,
                presentation,
                menu,
            } => trays.update(id, &presentation, &menu),
            NativeApplicationShellOperation::RemoveTray { id } => trays.remove(id),
            NativeApplicationShellOperation::SetTaskbarDockState(state) => set_dock_state(state),
        }
    }
}

fn set_dock_state(state: incular_platform::TaskbarDockState) -> Result<(), ApplicationShellError> {
    if state.progress != incular_platform::TaskbarProgress::None {
        return Err(ApplicationShellError::Unsupported(
            ApplicationShellFeature::TaskbarProgress,
        ));
    }
    if state.overlay_icon.is_some() {
        return Err(ApplicationShellError::Unsupported(
            ApplicationShellFeature::TaskbarOverlayIcon,
        ));
    }
    let mtm = MainThreadMarker::new().ok_or_else(|| {
        ApplicationShellError::NativeFailure(
            "macOS Dock state must be updated on the main thread".to_owned(),
        )
    })?;
    let application = objc2_app_kit::NSApplication::sharedApplication(mtm);
    let badge = match state.badge {
        incular_platform::ApplicationBadge::None => None,
        incular_platform::ApplicationBadge::Count(value) => Some(value.to_string()),
        incular_platform::ApplicationBadge::Text(value) => Some(value),
    };
    let badge = badge.as_deref().map(NSString::from_str);
    application.dockTile().setBadgeLabel(badge.as_deref());
    Ok(())
}
