//! Between the app's calls and the system: permission, order, and the way of
//! a response back.

use super::{Capabilities, Notification, QUEUE, Response};
use crate::{
    CapabilitySupport,
    device::{
        DeviceError, DeviceEventHub, DeviceEventSender, DeviceFuture, DeviceHost, DeviceReply,
        FakeHost, spawn,
    },
    links::{Url, is_link},
    permissions::{self, Permission, PermissionStatus},
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// What an application asks of its host.
#[derive(Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "a request is made once and moved a few times"
)]
pub enum NotificationRequest {
    /// To answer before the handler returns.
    Capabilities { reply: DeviceReply<Capabilities> },
    Show {
        notification: Notification,
        reply: DeviceReply<()>,
    },
    Cancel {
        /// `None` for all.
        id: Option<String>,
        reply: DeviceReply<()>,
    },
    /// The app listens until it drops its end.
    Responses { sender: DeviceEventSender<Response> },
}

/// The app as `Incular.toml` declares it. Windows and Linux learn it from the
/// app itself, to show its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclaredApp {
    id: String,
    name: String,
}

impl DeclaredApp {
    /// Reads what `cargo incular` passes to the build as `INCULAR_APP`: the
    /// app's id, a space and its name.
    #[must_use]
    pub fn parse(declared: &str) -> Option<Self> {
        let (id, name) = declared.split_once(' ')?;
        let is_whole = !id.is_empty() && !name.trim().is_empty();
        is_whole.then(|| Self {
            id: id.to_owned(),
            name: name.trim().to_owned(),
        })
    }

    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// A system's notifications, for shells. Calls come from any thread, one after
/// the other: the next waits for the reply to the last.
pub trait NotificationHost: Send + Sync {
    /// Shows it, or has the system show it at its time, in place of any other
    /// with its id. The user allowed it and the system has all it needs.
    fn show(&self, notification: Notification, reply: DeviceReply<()>);

    /// Takes the notification `id`, or all of the app for `None`, away from
    /// the screen and from those to show later.
    fn cancel(&self, id: Option<String>, reply: DeviceReply<()>);
}

pub(super) static HOST: DeviceHost<NotificationRequest> = DeviceHost::new();

static RESPONSES: DeviceEventHub<Response> = DeviceEventHub::keeping_unheard(QUEUE);

static OPENER: DeviceHost<Option<Url>> = DeviceHost::new();

/// Installs the system's notifications, for shells, in place of any earlier
/// ones.
pub fn install_host(capabilities: Capabilities, host: impl NotificationHost + 'static) {
    let calls = Arc::new(Calls {
        capabilities,
        host,
        waiting: Mutex::default(),
    });
    HOST.install(move |request| match request {
        NotificationRequest::Capabilities { reply } => reply.send(Ok(capabilities)),
        NotificationRequest::Responses { sender } => RESPONSES.add(sender),
        NotificationRequest::Show { .. } | NotificationRequest::Cancel { .. } => {
            calls.add(request);
        }
    });
}

/// Installs what brings the app to the front for a response, and opens the
/// link if it has one, for shells. `open` may be called from any thread.
/// Responses from before wait for it.
pub fn install_opener(open: impl Fn(Option<Url>) + Send + Sync + 'static) {
    OPENER.install(open);
}

/// Hands a response to everyone who listens to
/// [`responses`](super::responses), and opens the app, for hosts. On any
/// thread.
pub fn deliver(response: &Response) {
    RESPONSES.send(response);
    let link = response.link.as_deref();
    OPENER.send(link.and_then(|link| Url::parse(link).ok()).filter(is_link));
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests. No permission is needed then.
///
/// ```
/// use incular_platform::notifications::{self, NotificationRequest, Response};
///
/// let _notifications = notifications::fake(|request| match request {
///     NotificationRequest::Capabilities { reply } => {
///         reply.send(Ok(notifications::Capabilities::default()));
///     }
///     NotificationRequest::Show { notification, reply } => {
///         println!("{}", notification.title);
///         reply.send(Ok(()));
///     }
///     NotificationRequest::Cancel { reply, .. } => reply.send(Ok(())),
///     // The user taps one.
///     NotificationRequest::Responses { sender } => sender.send(Response::tap("stand-up")),
/// });
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(NotificationRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}

/// Makes the calls to a host in the order of the app's: a notification that is
/// cancelled while the user is still asked must not show afterwards.
struct Calls<H> {
    capabilities: Capabilities,
    host: H,
    waiting: Mutex<Waiting>,
}

#[derive(Default)]
struct Waiting {
    calls: VecDeque<NotificationRequest>,
    /// A task works through `calls`.
    busy: bool,
}

impl<H: NotificationHost + 'static> Calls<H> {
    fn add(self: &Arc<Self>, call: NotificationRequest) {
        {
            let mut waiting = self.lock();
            waiting.calls.push_back(call);
            if std::mem::replace(&mut waiting.busy, true) {
                return;
            }
        }
        // Made here, so that it also ends with a task that never ran.
        let mut turn = Turn {
            calls: self.clone(),
            finished: false,
        };
        drop(spawn(async move {
            while let Some(call) = turn.next() {
                turn.calls.make(call).await;
            }
            Ok(())
        }));
    }

    async fn make(&self, call: NotificationRequest) {
        match call {
            NotificationRequest::Show {
                notification,
                reply,
            } => {
                let shown = match self.prepare(&notification).await {
                    Ok(()) => {
                        let (done, shown) = DeviceFuture::channel();
                        self.host.show(notification, done);
                        shown.await
                    }
                    Err(error) => Err(error),
                };
                reply.send(shown);
            }
            NotificationRequest::Cancel { id, reply } => {
                let (done, cancelled) = DeviceFuture::channel();
                self.host.cancel(id, done);
                reply.send(cancelled.await);
            }
            NotificationRequest::Capabilities { .. } | NotificationRequest::Responses { .. } => {}
        }
    }

    /// Asks the user only if the system can show it then.
    async fn prepare(&self, notification: &Notification) -> Result<(), DeviceError> {
        const NOTIFICATIONS: Permission = Permission::Notifications;
        let unsupported = CapabilitySupport::Unsupported;
        if self.capabilities.show == unsupported {
            return Err(DeviceError::Unsupported);
        }
        let mut status = permissions::status(NOTIFICATIONS).await?;
        if (notification.at.is_some() && self.capabilities.schedule == unsupported)
            || (!notification.actions.is_empty() && self.capabilities.actions == unsupported)
        {
            return Err(DeviceError::Unsupported);
        }
        if status == PermissionStatus::NotDetermined {
            status = permissions::request(NOTIFICATIONS).await?;
        }
        status.require(NOTIFICATIONS)
    }
}

impl<H> Calls<H> {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The task that works through the calls.
struct Turn<H> {
    calls: Arc<Calls<H>>,
    finished: bool,
}

impl<H> Turn<H> {
    fn next(&mut self) -> Option<NotificationRequest> {
        let mut waiting = self.calls.lock();
        let call = waiting.calls.pop_front();
        // Under the lock: a call that comes next starts another task.
        waiting.busy = call.is_some();
        self.finished = call.is_none();
        call
    }
}

impl<H> Drop for Turn<H> {
    /// When the application ends first, the calls that wait are dropped, which
    /// tells their callers.
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let left = {
            let mut waiting = self.calls.lock();
            waiting.busy = false;
            std::mem::take(&mut waiting.calls)
        };
        drop(left);
    }
}
