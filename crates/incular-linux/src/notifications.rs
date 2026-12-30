//! Notifications through the desktop's own service,
//! `org.freedesktop.Notifications`. It keeps none for later and reports taps
//! only while the app runs.

use futures_util::{
    StreamExt as _,
    future::{Either, select},
};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply, spawn},
    notifications::{
        Capabilities, DeclaredApp, Notification, NotificationHost, Response, deliver, install_host,
    },
};
use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use zbus::{MatchRule, Message, MessageStream, connection, message, zvariant::Value};

const SERVICE: &str = "org.freedesktop.Notifications";

/// The action of the service's specification for a click on the notification.
const TAP: &str = "default";

pub(super) fn install(app: Option<&DeclaredApp>) {
    let (supported, unsupported) = (CapabilitySupport::Supported, CapabilitySupport::Unsupported);
    install_host(
        Capabilities::new(supported)
            .schedule(unsupported)
            .launch(unsupported),
        LinuxNotifications(Arc::new(Shared {
            app_name: app.map_or_else(program_name, |app| app.name().to_owned()),
            desktop_entry: app.map(|app| app.id().to_owned()),
            service: Mutex::default(),
            shown: Mutex::default(),
        })),
    );
}

fn program_name() -> String {
    std::env::current_exe()
        .ok()
        .as_deref()
        .and_then(|path| path.file_stem())
        .map_or_else(
            || "Incular".into(),
            |name| name.to_string_lossy().into_owned(),
        )
}

struct LinuxNotifications(Arc<Shared>);

struct Shared {
    app_name: String,
    /// Names the file that has the app's icon, if the app is installed.
    desktop_entry: Option<String>,
    /// Made for the first notification.
    service: Mutex<Option<Service>>,
    /// What shows now, by the service's number for it.
    shown: Mutex<HashMap<u32, Shown>>,
}

struct Shown {
    id: String,
    tap: Response,
    actions: Vec<Response>,
}

#[derive(Clone)]
struct Service {
    proxy: NotificationsProxy<'static>,
    has_actions: bool,
    has_markup: bool,
}

#[zbus::proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications",
    gen_blocking = false
)]
trait Notifications {
    #[allow(clippy::too_many_arguments, reason = "the service's own method")]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;

    fn close_notification(&self, id: u32) -> zbus::Result<()>;

    fn get_capabilities(&self) -> zbus::Result<Vec<String>>;
}

impl NotificationHost for LinuxNotifications {
    fn show(&self, notification: Notification, reply: DeviceReply<()>) {
        let shared = self.0.clone();
        run(reply, async move { shared.show(&notification).await });
    }

    fn cancel(&self, id: Option<String>, reply: DeviceReply<()>) {
        let shared = self.0.clone();
        run(reply, async move { shared.cancel(id.as_deref()).await });
    }
}

fn run(
    reply: DeviceReply<()>,
    work: impl Future<Output = Result<(), DeviceError>> + Send + 'static,
) {
    drop(spawn(async move {
        reply.send(work.await);
        Ok(())
    }));
}

impl Shared {
    async fn show(self: &Arc<Self>, notification: &Notification) -> Result<(), DeviceError> {
        let service = self.service().await?;
        if !notification.actions.is_empty() && !service.has_actions {
            return Err(DeviceError::Unsupported);
        }
        let keys: Vec<_> = (0..notification.actions.len())
            .map(|index| index.to_string())
            .collect();
        // Some desktops show the label of the click as a button.
        let mut actions = vec![TAP, "Open"];
        for (key, action) in keys.iter().zip(&notification.actions) {
            actions.extend([key.as_str(), action.label.as_str()]);
        }
        let mut hints = HashMap::new();
        if let Some(entry) = &self.desktop_entry {
            hints.insert("desktop-entry", Value::from(entry.as_str()));
        }
        if notification.silent {
            hints.insert("suppress-sound", Value::from(true));
        }
        let body = if service.has_markup {
            escape(&notification.body)
        } else {
            notification.body.clone()
        };
        let replaced = self.number_of(&notification.id).unwrap_or(0);
        let number = service
            .proxy
            .notify(
                &self.app_name,
                replaced,
                "",
                &notification.title,
                &body,
                &actions,
                hints,
                -1,
            )
            .await
            .map_err(service_error)?;
        let mut shown = self.shown();
        shown.remove(&replaced);
        shown.insert(
            number,
            Shown {
                id: notification.id.clone(),
                tap: notification.response(None),
                actions: notification
                    .actions
                    .iter()
                    .map(|action| notification.response(Some(action)))
                    .collect(),
            },
        );
        Ok(())
    }

    async fn cancel(self: &Arc<Self>, id: Option<&str>) -> Result<(), DeviceError> {
        let numbers: Vec<u32> = {
            let mut shown = self.shown();
            shown
                .extract_if(|_, shown| id.is_none_or(|id| shown.id == id))
                .map(|(number, _)| number)
                .collect()
        };
        if numbers.is_empty() {
            return Ok(());
        }
        let service = self.service().await?;
        for number in numbers {
            // The service answers with an error if the user was faster.
            let _ = service.proxy.close_notification(number).await;
        }
        Ok(())
    }

    /// Connects to the service and listens to it, once.
    async fn service(self: &Arc<Self>) -> Result<Service, DeviceError> {
        if let Some(service) = &*lock(&self.service) {
            return Ok(service.clone());
        }
        // One call waits for the other, so a service that hangs must not take all.
        let connection = connection::Builder::session()
            .map_err(service_error)?
            .method_timeout(Duration::from_secs(25))
            .build()
            .await
            .map_err(service_error)?;
        let proxy = NotificationsProxy::new(&connection)
            .await
            .map_err(service_error)?;
        // Starts the service if need be, or says that there is none.
        let capabilities = proxy.get_capabilities().await.map_err(service_error)?;
        let has = |name: &str| capabilities.iter().any(|capability| capability == name);
        let service = Service {
            has_actions: has("actions"),
            has_markup: has("body-markup"),
            proxy,
        };
        let signals = MatchRule::builder()
            .msg_type(message::Type::Signal)
            .sender(SERVICE)
            .and_then(|rule| rule.interface(SERVICE))
            .map_err(service_error)?
            .build();
        let mut signals = MessageStream::for_match_rule(signals, &connection, None)
            .await
            .map_err(service_error)?;
        let mut owners = service
            .proxy
            .inner()
            .receive_owner_changed()
            .await
            .map_err(service_error)?;
        let shared = Arc::downgrade(self);
        drop(spawn(async move {
            loop {
                let signal = match select(signals.next(), owners.next()).await {
                    Either::Left((Some(signal), _)) => signal,
                    // Another service, or a new run of it, starts its numbers
                    // again: those of before may be another app's now.
                    Either::Left((None, _)) | Either::Right(_) => break,
                };
                let Some(shared) = shared.upgrade() else {
                    return Ok(());
                };
                if let Ok(signal) = signal {
                    shared.handle(&signal);
                }
            }
            // Also when the desktop closed the connection. The next notification
            // opens another.
            if let Some(shared) = shared.upgrade() {
                *lock(&shared.service) = None;
                shared.shown().clear();
            }
            Ok(())
        }));
        *lock(&self.service) = Some(service.clone());
        Ok(service)
    }

    /// The service tells every app about every notification.
    fn handle(self: &Arc<Self>, signal: &Message) {
        let header = signal.header();
        let body = signal.body();
        match header.member().map(|member| member.as_str()) {
            Some("ActionInvoked") => {
                let Ok((number, key)) = body.deserialize::<(u32, &str)>() else {
                    return;
                };
                let Some(pressed) = self.shown().remove(&number) else {
                    return;
                };
                if key == TAP {
                    deliver(&pressed.tap);
                } else if let Some(response) = key
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| pressed.actions.get(index))
                {
                    deliver(response);
                }
                // Not every desktop takes it away by itself.
                let shared = self.clone();
                drop(spawn(async move {
                    let service = shared.service().await?;
                    let _ = service.proxy.close_notification(number).await;
                    Ok(())
                }));
            }
            Some("NotificationClosed") => {
                if let Ok((number, _reason)) = body.deserialize::<(u32, u32)>() {
                    self.shown().remove(&number);
                }
            }
            _ => {}
        }
    }

    fn number_of(&self, id: &str) -> Option<u32> {
        let shown = self.shown();
        shown
            .iter()
            .find_map(|(number, shown)| (shown.id == id).then_some(*number))
    }

    fn shown(&self) -> MutexGuard<'_, HashMap<u32, Shown>> {
        lock(&self.shown)
    }
}

/// Nothing panics under the locks.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The body may hold a little HTML, where the desktop says so.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn service_error(error: zbus::Error) -> DeviceError {
    match error {
        // There is no session bus, or nothing on it that shows notifications.
        zbus::Error::Address(_) | zbus::Error::InputOutput(_) => DeviceError::Unavailable,
        zbus::Error::MethodError(name, ..)
            if matches!(
                name.as_str(),
                "org.freedesktop.DBus.Error.ServiceUnknown"
                    | "org.freedesktop.DBus.Error.NameHasNoOwner"
            ) =>
        {
            DeviceError::Unavailable
        }
        error => DeviceError::Platform {
            code: 0,
            message: error.to_string(),
        },
    }
}
