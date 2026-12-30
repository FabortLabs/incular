//! Linux application-shell integration through StatusNotifierItem, with the
//! Cargo feature `tray`. Without it, the capability reports unsupported and
//! requests fail with [`ApplicationShellError::Unsupported`].

#[cfg(feature = "tray")]
use incular_desktop::emit_shell_event;
use incular_desktop::{ShellEventRegistration, ShellEventSink};
use incular_platform::{
    ApplicationShellError, CapabilitySupport, NativeWindowSystem, PlatformCapabilities,
};
#[cfg(feature = "tray")]
use incular_platform::{TrayItemId, WindowIcon};
#[cfg(feature = "tray")]
use incular_runtime::NativeApplicationShellEvent;
use incular_runtime::{NativeApplicationShellOperation, NativeApplicationShellRequest};
#[cfg(feature = "tray")]
use incular_widgets::{PlatformMenuEvent, PlatformMenuSnapshot, PlatformMenuSnapshotNode};
#[cfg(feature = "tray")]
use std::collections::HashMap;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Default)]
pub(crate) struct LinuxApplicationShell {
    inner: Rc<LinuxApplicationShellInner>,
}

// Field order is drop order: the event sink is released after native resources.
#[derive(Default)]
struct LinuxApplicationShellInner {
    #[cfg(feature = "tray")]
    trays: RefCell<HashMap<TrayItemId, ksni::blocking::Handle<LinuxTray>>>,
    events: RefCell<Option<ShellEventRegistration>>,
}

impl Drop for LinuxApplicationShellInner {
    fn drop(&mut self) {
        #[cfg(feature = "tray")]
        for (_, tray) in self.trays.get_mut().drain() {
            tray.shutdown().wait();
        }
    }
}

impl LinuxApplicationShell {
    pub(crate) fn refine_capabilities(
        &self,
        system: NativeWindowSystem,
        capabilities: &mut PlatformCapabilities,
    ) {
        let shell_supported = matches!(
            system,
            NativeWindowSystem::X11 | NativeWindowSystem::Wayland
        );
        let tray = CapabilitySupport::from_supported(shell_supported && cfg!(feature = "tray"));
        let unsupported = CapabilitySupport::Unsupported;
        let services = &mut capabilities.application_services;
        services.tray_or_status_item = tray;
        services.taskbar_progress = unsupported;
        services.application_badge = unsupported;
        services.taskbar_overlay_icon = unsupported;
    }

    pub(crate) fn start_watch(&self, sink: ShellEventSink) {
        let registration = ShellEventRegistration::install(sink);
        *self.inner.events.borrow_mut() = Some(registration);
    }

    pub(crate) fn apply(
        &self,
        system: NativeWindowSystem,
        request: NativeApplicationShellRequest,
        _target_window: Option<&winit::window::Window>,
    ) -> Result<(), ApplicationShellError> {
        if !matches!(
            system,
            NativeWindowSystem::X11 | NativeWindowSystem::Wayland
        ) {
            return Err(ApplicationShellError::Unsupported(
                request.operation.required_feature(),
            ));
        }
        match request.operation {
            #[cfg(not(feature = "tray"))]
            operation @ (NativeApplicationShellOperation::CreateTray { .. }
            | NativeApplicationShellOperation::UpdateTray { .. }
            | NativeApplicationShellOperation::RemoveTray { .. }) => Err(
                ApplicationShellError::Unsupported(operation.required_feature()),
            ),
            #[cfg(feature = "tray")]
            NativeApplicationShellOperation::CreateTray {
                id,
                presentation,
                menu,
            } => {
                use ksni::blocking::TrayMethods;
                // A Flatpak's sandbox refuses the name that the tray would
                // own. The desktop finds the icon by its connection too.
                let sandboxed = std::path::Path::new("/.flatpak-info").exists();
                let handle = LinuxTray::new(id, presentation, menu)
                    .disable_dbus_name(sandboxed)
                    .spawn()
                    .map_err(native_failure)?;
                self.inner.trays.borrow_mut().insert(id, handle);
                Ok(())
            }
            #[cfg(feature = "tray")]
            NativeApplicationShellOperation::UpdateTray {
                id,
                presentation,
                menu,
            } => {
                let trays = self.inner.trays.borrow();
                let tray = trays.get(&id).ok_or(ApplicationShellError::StaleResource)?;
                tray.update(|tray| {
                    tray.presentation = presentation;
                    tray.menu = menu;
                })
                .ok_or_else(|| {
                    ApplicationShellError::NativeFailure(
                        "Linux StatusNotifierItem service stopped before update".to_owned(),
                    )
                })?;
                Ok(())
            }
            #[cfg(feature = "tray")]
            NativeApplicationShellOperation::RemoveTray { id } => {
                let tray = self
                    .inner
                    .trays
                    .borrow_mut()
                    .remove(&id)
                    .ok_or(ApplicationShellError::StaleResource)?;
                tray.shutdown().wait();
                Ok(())
            }
            NativeApplicationShellOperation::SetTaskbarDockState(state) => {
                Err(ApplicationShellError::Unsupported(state.required_feature()))
            }
        }
    }
}

#[cfg(feature = "tray")]
struct LinuxTray {
    id: TrayItemId,
    presentation: incular_platform::TrayItemPresentation,
    menu: PlatformMenuSnapshot,
}

#[cfg(feature = "tray")]
impl LinuxTray {
    fn new(
        id: TrayItemId,
        presentation: incular_platform::TrayItemPresentation,
        menu: PlatformMenuSnapshot,
    ) -> Self {
        Self {
            id,
            presentation,
            menu,
        }
    }
}

#[cfg(feature = "tray")]
impl ksni::Tray for LinuxTray {
    fn id(&self) -> String {
        format!("incular-{}-{}", self.id.index(), self.id.generation())
    }

    fn title(&self) -> String {
        self.presentation
            .title
            .clone()
            .unwrap_or_else(|| "Incular".to_owned())
    }

    fn status(&self) -> ksni::Status {
        if self.presentation.visible {
            ksni::Status::Active
        } else {
            ksni::Status::Passive
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        emit_shell_event(NativeApplicationShellEvent::TrayActivated { id: self.id });
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.presentation
            .icon
            .as_ref()
            .map_or_else(Vec::new, |icon| vec![linux_icon(icon)])
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.presentation.title.clone().unwrap_or_default(),
            description: self.presentation.tooltip.clone().unwrap_or_default(),
            icon_pixmap: self.icon_pixmap(),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        self.menu
            .menus
            .iter()
            .map(|node| linux_menu_node(self.id, node))
            .collect()
    }
}

#[cfg(feature = "tray")]
fn linux_icon(icon: &WindowIcon) -> ksni::Icon {
    let mut data = Vec::with_capacity(icon.rgba().len());
    let (pixels, remainder) = icon.rgba().as_chunks::<4>();
    debug_assert!(remainder.is_empty());
    for pixel in pixels {
        data.extend_from_slice(&[pixel[3], pixel[0], pixel[1], pixel[2]]);
    }
    ksni::Icon {
        width: icon.width() as i32,
        height: icon.height() as i32,
        data,
    }
}

#[cfg(feature = "tray")]
fn linux_menu_node(tray: TrayItemId, node: &PlatformMenuSnapshotNode) -> ksni::MenuItem<LinuxTray> {
    if node.separator {
        return ksni::MenuItem::Separator;
    }
    if !node.children.is_empty() {
        return ksni::menu::SubMenu {
            label: node.label.clone(),
            enabled: node.enabled,
            submenu: node
                .children
                .iter()
                .map(|child| linux_menu_node(tray, child))
                .collect(),
            ..Default::default()
        }
        .into();
    }
    let item_id = node.id.clone();
    ksni::menu::StandardItem {
        label: node.label.clone(),
        enabled: node.enabled,
        activate: Box::new(move |_| {
            emit_shell_event(NativeApplicationShellEvent::TrayMenu {
                id: tray,
                event: PlatformMenuEvent::Selected(item_id.clone()),
            });
        }),
        ..Default::default()
    }
    .into()
}

#[cfg(feature = "tray")]
fn native_failure(error: impl std::fmt::Display) -> ApplicationShellError {
    ApplicationShellError::NativeFailure(error.to_string())
}
