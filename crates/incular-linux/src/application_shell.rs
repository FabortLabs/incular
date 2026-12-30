//! Linux application-shell integration through StatusNotifierItem and the
//! freedesktop.org notification service.
//!
//! Each service is a Cargo feature (`tray`, `notifications`). Without one,
//! its capability reports unsupported and its requests fail with
//! [`ApplicationShellError::Unsupported`], so applications that never use
//! it do not link its D-Bus client.

#[cfg(any(feature = "tray", feature = "notifications"))]
use incular_desktop::emit_shell_event;
use incular_desktop::{ShellEventRegistration, ShellEventSink};
use incular_platform::{
    ApplicationShellError, CapabilitySupport, NativeWindowSystem, PlatformCapabilities,
};
#[cfg(feature = "tray")]
use incular_platform::{TrayItemId, WindowIcon};
#[cfg(any(feature = "tray", feature = "notifications"))]
use incular_runtime::NativeApplicationShellEvent;
use incular_runtime::{NativeApplicationShellOperation, NativeApplicationShellRequest};
#[cfg(feature = "tray")]
use incular_widgets::{PlatformMenuEvent, PlatformMenuSnapshot, PlatformMenuSnapshotNode};
#[cfg(any(feature = "tray", feature = "notifications"))]
use std::collections::HashMap;
#[cfg(feature = "notifications")]
use std::{
    cell::Cell,
    sync::{Arc, Mutex},
};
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
    #[cfg(feature = "notifications")]
    notifications:
        RefCell<HashMap<incular_platform::NotificationId, Arc<notify_rust::NotificationHandle>>>,
    #[cfg(feature = "notifications")]
    notification_watches: Arc<Mutex<HashMap<incular_platform::NotificationId, u64>>>,
    #[cfg(feature = "notifications")]
    next_notification_watch: Cell<u64>,
    events: RefCell<Option<ShellEventRegistration>>,
}

impl Drop for LinuxApplicationShellInner {
    fn drop(&mut self) {
        #[cfg(feature = "notifications")]
        self.notification_watches
            .lock()
            .expect("Linux notification watch lock")
            .clear();
        #[cfg(feature = "tray")]
        for (_, tray) in self.trays.get_mut().drain() {
            tray.shutdown().wait();
        }
        #[cfg(feature = "notifications")]
        for (_, notification) in self.notifications.get_mut().drain() {
            pollster::block_on(notification.close_async());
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
        let notifications =
            CapabilitySupport::from_supported(shell_supported && cfg!(feature = "notifications"));
        let unsupported = CapabilitySupport::Unsupported;
        let services = &mut capabilities.application_services;
        services.tray_or_status_item = tray;
        services.notifications = notifications;
        services.notification_actions = notifications;
        services.notification_update = notifications;
        services.notification_dismiss = notifications;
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
            #[cfg(not(feature = "notifications"))]
            operation @ (NativeApplicationShellOperation::ShowNotification { .. }
            | NativeApplicationShellOperation::UpdateNotification { .. }
            | NativeApplicationShellOperation::CloseNotification { .. }) => Err(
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
            #[cfg(feature = "notifications")]
            NativeApplicationShellOperation::ShowNotification { id, presentation } => {
                let notification = linux_notification(&presentation)?;
                let watch_generation = self.install_notification_watch(id);
                let handle = Arc::new(notification.show().map_err(|error| {
                    self.remove_notification_watch(id, watch_generation);
                    native_failure(error)
                })?);
                if let Err(error) = watch_notification(
                    id,
                    watch_generation,
                    Arc::clone(&self.inner.notification_watches),
                    Arc::clone(&handle),
                ) {
                    self.remove_notification_watch(id, watch_generation);
                    pollster::block_on(handle.close_async());
                    return Err(error);
                }
                self.inner.notifications.borrow_mut().insert(id, handle);
                Ok(())
            }
            #[cfg(feature = "notifications")]
            NativeApplicationShellOperation::UpdateNotification { id, presentation } => {
                let native_id = {
                    let notifications = self.inner.notifications.borrow();
                    notifications
                        .get(&id)
                        .ok_or(ApplicationShellError::StaleResource)?
                        .id()
                };
                let mut notification = linux_notification(&presentation)?;
                notification.id(native_id);
                let previous_watch = self.current_notification_watch(id);
                let watch_generation = self.install_notification_watch(id);
                let handle = match notification.show() {
                    Ok(handle) => Arc::new(handle),
                    Err(error) => {
                        self.restore_notification_watch(id, watch_generation, previous_watch);
                        return Err(native_failure(error));
                    }
                };
                if let Err(error) = watch_notification(
                    id,
                    watch_generation,
                    Arc::clone(&self.inner.notification_watches),
                    Arc::clone(&handle),
                ) {
                    // The original watcher is still subscribed to the same
                    // freedesktop notification ID. Re-authorize it rather than
                    // leave the successfully replaced native notification with
                    // no event path at all.
                    self.restore_notification_watch(id, watch_generation, previous_watch);
                    self.inner.notifications.borrow_mut().insert(id, handle);
                    return Err(error);
                }
                self.inner.notifications.borrow_mut().insert(id, handle);
                Ok(())
            }
            #[cfg(feature = "notifications")]
            NativeApplicationShellOperation::CloseNotification { id } => {
                self.clear_notification_watch(id);
                let handle = self
                    .inner
                    .notifications
                    .borrow_mut()
                    .remove(&id)
                    .ok_or(ApplicationShellError::StaleResource)?;
                pollster::block_on(handle.close_async());
                Ok(())
            }
            NativeApplicationShellOperation::SetTaskbarDockState(state) => {
                Err(ApplicationShellError::Unsupported(state.required_feature()))
            }
        }
    }
}

#[cfg(feature = "notifications")]
impl LinuxApplicationShell {
    fn install_notification_watch(&self, id: incular_platform::NotificationId) -> u64 {
        let generation = self.inner.next_notification_watch.get();
        self.inner.next_notification_watch.set(
            generation
                .checked_add(1)
                .expect("Linux notification watch generation exhausted"),
        );
        self.inner
            .notification_watches
            .lock()
            .expect("Linux notification watch lock")
            .insert(id, generation);
        generation
    }

    fn current_notification_watch(&self, id: incular_platform::NotificationId) -> Option<u64> {
        self.inner
            .notification_watches
            .lock()
            .expect("Linux notification watch lock")
            .get(&id)
            .copied()
    }

    fn restore_notification_watch(
        &self,
        id: incular_platform::NotificationId,
        attempted: u64,
        previous: Option<u64>,
    ) {
        let mut watches = self
            .inner
            .notification_watches
            .lock()
            .expect("Linux notification watch lock");
        if watches.get(&id).copied() != Some(attempted) {
            return;
        }
        match previous {
            Some(previous) => {
                watches.insert(id, previous);
            }
            None => {
                watches.remove(&id);
            }
        }
    }

    fn remove_notification_watch(&self, id: incular_platform::NotificationId, expected: u64) {
        let mut watches = self
            .inner
            .notification_watches
            .lock()
            .expect("Linux notification watch lock");
        if watches.get(&id).copied() == Some(expected) {
            watches.remove(&id);
        }
    }

    fn clear_notification_watch(&self, id: incular_platform::NotificationId) {
        self.inner
            .notification_watches
            .lock()
            .expect("Linux notification watch lock")
            .remove(&id);
    }
}

#[cfg(feature = "notifications")]
fn linux_notification(
    presentation: &incular_platform::NotificationPresentation,
) -> Result<notify_rust::Notification, ApplicationShellError> {
    let mut notification = notify_rust::Notification::new();
    notification
        .summary(&presentation.title)
        .body(&presentation.body);
    if let Some(icon) = presentation.icon.as_ref() {
        let image = notify_rust::Image::from_rgba(
            i32::try_from(icon.width()).map_err(native_failure)?,
            i32::try_from(icon.height()).map_err(native_failure)?,
            icon.rgba().to_vec(),
        )
        .map_err(native_failure)?;
        notification.image_data(image);
    }
    for action in &presentation.actions {
        notification.action(action.id.as_str(), &action.label);
    }
    Ok(notification)
}

#[cfg(feature = "notifications")]
fn watch_notification(
    id: incular_platform::NotificationId,
    generation: u64,
    watches: Arc<Mutex<HashMap<incular_platform::NotificationId, u64>>>,
    handle: Arc<notify_rust::NotificationHandle>,
) -> Result<(), ApplicationShellError> {
    std::thread::Builder::new()
        .name("incular-notification".into())
        .spawn(move || {
            pollster::block_on(handle.wait_for_action_async(move |response| {
                let current = {
                    let mut watches = watches.lock().expect("Linux notification watch lock");
                    if watches.get(&id).copied() != Some(generation) {
                        false
                    } else {
                        watches.remove(&id);
                        true
                    }
                };
                if !current {
                    return;
                }
                let event = match response {
                    notify_rust::NotificationResponse::Default => {
                        NativeApplicationShellEvent::NotificationActivated { id }
                    }
                    notify_rust::NotificationResponse::Action(action) => {
                        NativeApplicationShellEvent::NotificationAction {
                            id,
                            action: incular_platform::NotificationActionId::new(action),
                        }
                    }
                    notify_rust::NotificationResponse::Closed(_) => {
                        NativeApplicationShellEvent::NotificationDismissed { id }
                    }
                    notify_rust::NotificationResponse::Reply(_) => return,
                };
                emit_shell_event(event);
            }));
        })
        .map(|_| ())
        .map_err(native_failure)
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

#[cfg(any(feature = "tray", feature = "notifications"))]
fn native_failure(error: impl std::fmt::Display) -> ApplicationShellError {
    ApplicationShellError::NativeFailure(error.to_string())
}
