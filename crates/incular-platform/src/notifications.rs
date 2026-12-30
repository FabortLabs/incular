//! Notifications, with the same calls on every platform: shown now or later,
//! with buttons, and heard of when the user taps them.
//!
//! ```
//! use incular_platform::notifications::Notification;
//!
//! # let _ =
//! Notification::new("Tea is ready").body("It has steeped for 4 minutes.").show();
//! ```
//!
//! `notifications = {}` under `[permissions]` in `Incular.toml` declares them.
//! The first [`show`](Notification::show) asks the user, unless
//! [`permissions::request`] did before.

mod host;

pub use host::{
    DeclaredApp, NotificationHost, NotificationRequest, deliver, fake, install_host, install_opener,
};

use crate::{
    CapabilitySupport,
    device::{DeviceError, DeviceEvents, DeviceFuture},
    links::{Url, is_link},
};
use host::HOST;
use incular_core::time::{Duration, SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize, Serializer};
use std::{
    future::Future,
    pin::pin,
    sync::atomic::{AtomicU64, Ordering},
    task::{Context, Poll, Waker},
};

#[cfg(doc)]
use crate::permissions;

/// What this system can do with notifications.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Capabilities {
    /// Whether they show at all.
    pub show: CapabilitySupport,
    /// Whether they can have [buttons](Notification::action).
    pub actions: CapabilitySupport,
    /// Whether the system shows them [later](Notification::at), even if the
    /// app has ended. Linux and browsers do not.
    pub schedule: CapabilitySupport,
    /// Whether a tap starts an app that has ended. Otherwise [`responses`]
    /// only reports taps while the app runs.
    pub launch: CapabilitySupport,
}

impl Capabilities {
    #[must_use]
    pub const fn new(show: CapabilitySupport) -> Self {
        Self {
            show,
            actions: show,
            schedule: show,
            launch: show,
        }
    }

    #[must_use]
    pub const fn actions(mut self, support: CapabilitySupport) -> Self {
        self.actions = support;
        self
    }

    #[must_use]
    pub const fn schedule(mut self, support: CapabilitySupport) -> Self {
        self.schedule = support;
        self
    }

    #[must_use]
    pub const fn launch(mut self, support: CapabilitySupport) -> Self {
        self.launch = support;
        self
    }
}

/// What this system can do with notifications. Everything is
/// [`Unknown`](CapabilitySupport::Unknown) before the application runs.
#[must_use]
pub fn capabilities() -> Capabilities {
    let answer = HOST.ask(|reply| NotificationRequest::Capabilities { reply });
    match pin!(answer).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(capabilities)) => capabilities,
        _ => Capabilities::default(),
    }
}

/// A notification to [`show`](Self::show).
///
/// ```
/// use incular_platform::notifications::Notification;
/// use std::time::Duration;
///
/// # let _ =
/// Notification::new("Stand-up in 5 minutes")
///     .id("stand-up")
///     .action("snooze", "Snooze")
///     .link("calendar://event/42")
///     .after(Duration::from_secs(55 * 60))
///     .show();
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[must_use = "nothing shows before `show`"]
pub struct Notification {
    pub id: String,
    pub title: String,
    pub body: String,
    pub actions: Vec<Action>,
    pub link: Option<String>,
    pub data: Option<String>,
    /// In JSON, the milliseconds since 1970.
    #[serde(serialize_with = "serialize_time")]
    pub at: Option<SystemTime>,
    pub silent: bool,
    pub android: AndroidOptions,
}

/// A button of a [`Notification`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Action {
    pub id: String,
    pub label: String,
}

impl Notification {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: unique_id(),
            title: title.into(),
            body: String::new(),
            actions: Vec::new(),
            link: None,
            data: None,
            at: None,
            silent: false,
            android: AndroidOptions::default(),
        }
    }

    /// Names the notification, to [`cancel`] it later. A new one with the same
    /// name replaces it. Without this it gets a name of its own.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = id.into();
        self
    }

    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = body.into();
        self
    }

    /// Adds a button. Pressing it opens the app, and [`responses`] reports
    /// `id`. Systems show two or three at most. Safari and Firefox have none:
    /// see [`Capabilities::actions`].
    pub fn action(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        self.actions.push(Action {
            id: id.into(),
            label: label.into(),
        });
        self
    }

    /// Where a tap leads. The outermost `Router` follows it, and
    /// [`links::incoming`](crate::links::incoming) reports it, like a link that
    /// opens the app. The app need not declare its scheme.
    pub fn link(mut self, address: impl AsRef<str>) -> Self {
        self.link = Some(address.as_ref().to_owned());
        self
    }

    /// What the app wants to know again when the user responds, such as an id.
    /// Systems have little room: on Windows, 5 KB for the notification with one
    /// copy of this, and one more for each button.
    pub fn data(mut self, data: impl Into<String>) -> Self {
        self.data = Some(data.into());
        self
    }

    /// Shows it at `time`, or now if that has passed. The system does it, so
    /// the app need not run. See [`Capabilities::schedule`].
    ///
    /// Android may take some minutes longer to save power, unless the app
    /// declares one of its permissions for exact alarms. iOS keeps only the 64
    /// that come soonest.
    pub fn at(mut self, time: SystemTime) -> Self {
        self.at = Some(time);
        self
    }

    /// Shows it when `delay` has passed; see [`at`](Self::at).
    pub fn after(self, delay: Duration) -> Self {
        match SystemTime::now().checked_add(delay) {
            Some(time) => self.at(time),
            // Past the end of time.
            None => self.at(UNIX_EPOCH + Duration::from_secs(u64::from(u32::MAX))),
        }
    }

    /// Makes no sound.
    pub fn silent(mut self) -> Self {
        self.silent = true;
        self
    }

    /// Options that only Android has. Other systems ignore them.
    pub fn android(mut self, options: impl FnOnce(AndroidOptions) -> AndroidOptions) -> Self {
        self.android = options(self.android);
        self
    }

    /// Shows or schedules it, after asking the user if they have not decided
    /// yet. In a browser, make the first call in a click handler.
    ///
    /// Calls take effect in their order. Answers when the system took the
    /// notification, or:
    ///
    /// - [`DeviceError::PermissionDenied`] when the user does not want any.
    /// - [`DeviceError::NotDeclared`] when `Incular.toml` lacks them.
    /// - [`DeviceError::Unsupported`] when the system cannot do one of the
    ///   things it has: see [`capabilities`].
    pub fn show(mut self) -> DeviceFuture<()> {
        if let Err(message) = self.normalize() {
            return DeviceFuture::ready(Err(DeviceError::Platform { code: 0, message }));
        }
        HOST.ask(|reply| NotificationRequest::Show {
            notification: self,
            reply,
        })
    }

    /// Checks what the app passed and drops what no system can show.
    fn normalize(&mut self) -> Result<(), String> {
        let is_name = |id: &str| !id.is_empty() && !id.contains(char::is_control);
        let ids = self.actions.iter().map(|action| &action.id);
        if let Some(id) = ids.chain([&self.id]).find(|id| !is_name(id)) {
            return Err(format!(
                "{id:?} cannot be the id of a notification or action"
            ));
        }
        if let Some(link) = &self.link
            && !Url::parse(link).is_ok_and(|url| is_link(&url))
        {
            return Err(format!(
                "{link:?} is not a link like \"notes://today\" that a notification can open"
            ));
        }
        let shown = |character: char| !character.is_control() || matches!(character, '\n' | '\t');
        self.title.retain(shown);
        self.body.retain(shown);
        for action in &mut self.actions {
            action.label.retain(shown);
        }
        self.at = self.at.filter(|time| *time > SystemTime::now());
        Ok(())
    }

    /// What [`responses`] reports when the user taps the notification, or
    /// presses the button `action`. For hosts, which keep it with the
    /// notification as JSON.
    #[must_use]
    pub fn response(&self, action: Option<&Action>) -> Response {
        Response {
            id: self.id.clone(),
            action: action.map(|action| action.id.clone()),
            data: self.data.clone(),
            link: self.link.clone().filter(|_| action.is_none()),
        }
    }
}

/// Different in each run of the app too: a notification outlives it.
fn unique_id() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("incular-{:x}-{count:x}", now.as_micros())
}

fn serialize_time<S: Serializer>(
    time: &Option<SystemTime>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    time.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|time| u64::try_from(time.as_millis()).unwrap_or(u64::MAX))
        .serialize(serializer)
}

/// What only Android has; see [`Notification::android`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct AndroidOptions {
    pub channel: Option<AndroidChannel>,
    pub icon: Option<String>,
}

/// A kind of notification that the user can turn off by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct AndroidChannel {
    pub id: String,
    pub name: String,
    pub heads_up: bool,
}

impl AndroidOptions {
    /// The channel it belongs to. The settings list channels by `name`, and
    /// the user can silence each. Without one it goes to a channel with the
    /// name of the app.
    #[must_use]
    pub fn channel(mut self, id: impl Into<String>, name: impl Into<String>) -> Self {
        self.channel = Some(AndroidChannel {
            id: id.into(),
            name: name.into(),
            heads_up: false,
        });
        self
    }

    /// Like [`channel`](Self::channel), for a channel whose notifications also
    /// slide over what is on screen. Only the user can change this once the
    /// channel exists.
    #[must_use]
    pub fn heads_up_channel(self, id: impl Into<String>, name: impl Into<String>) -> Self {
        let mut options = self.channel(id, name);
        if let Some(channel) = &mut options.channel {
            channel.heads_up = true;
        }
        options
    }

    /// The small icon, by the name of a drawable in `platform/android/res`.
    /// Android draws only its outline. The drawable `ic_notification` is the
    /// default, and without one, the outline of the app's icon. Names that
    /// start with `ic_notification` survive the shrinking of release builds.
    #[must_use]
    pub fn icon(mut self, drawable: impl Into<String>) -> Self {
        self.icon = Some(drawable.into());
        self
    }
}

/// What the user did with a notification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Response {
    /// The notification's [name](Notification::id).
    pub id: String,
    /// The button they pressed. `None` when they tapped the notification.
    pub action: Option<String>,
    /// The notification's [data](Notification::data).
    pub data: Option<String>,
    /// The [link](Notification::link) the app opens for this tap.
    pub link: Option<String>,
}

impl Response {
    /// A tap on the notification `id`, for tests.
    #[must_use]
    pub fn tap(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            action: None,
            data: None,
            link: None,
        }
    }

    /// Reads what a host kept as JSON.
    #[must_use]
    pub fn from_json(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("strings become JSON")
    }
}

/// How many responses wait for a slow reader; a person makes them one by one.
const QUEUE: usize = 16;

/// The notifications the user taps and the buttons they press, from the one
/// that started the app on. The system brings the app to the front for each.
///
/// Those that come while nobody listens wait for the next call. Everyone who
/// listens gets the ones after. Swiping a notification away is not reported.
///
/// ```
/// use incular_platform::notifications;
///
/// # async fn listen() -> Result<(), incular_platform::device::DeviceError> {
/// let mut responses = notifications::responses();
/// while let Some(response) = responses.try_next().await? {
///     if response.action.as_deref() == Some("snooze") {
///         println!("remind me of {} later", response.id);
///     }
/// }
/// # Ok(())
/// # }
/// ```
pub fn responses() -> DeviceEvents<Response> {
    let (sender, events) = DeviceEvents::channel(QUEUE);
    HOST.send(NotificationRequest::Responses { sender });
    events
}

/// Takes the notification `id` away, or keeps it from showing if it was to
/// show later. It is no error if there is none.
///
/// Linux and browsers may no longer know the notifications of an app that has
/// ended.
pub fn cancel(id: impl Into<String>) -> DeviceFuture<()> {
    let id = Some(id.into());
    HOST.ask(|reply| NotificationRequest::Cancel { id, reply })
}

/// [Cancels](cancel) all notifications of the app.
pub fn cancel_all() -> DeviceFuture<()> {
    HOST.ask(|reply| NotificationRequest::Cancel { id: None, reply })
}
