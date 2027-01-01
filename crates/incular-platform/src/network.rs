//! Whether the device is connected to a network, and when that changes.
//!
//! Connected does not mean that the internet works: the router may have lost
//! its line, a hotel may want a sign-in first, and a server may be down. Use
//! this to say why something does not load, or to try again. To find out
//! whether a server answers, ask it.

use crate::{
    CapabilitySupport,
    device::{
        DeviceError, DeviceEventSender, DeviceEvents, DeviceFuture, DeviceHost, DeviceReply,
        FakeHost, sleep, spawn,
    },
};
use std::{
    fmt,
    future::Future,
    pin::pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
    time::Duration,
};

/// What this system tells about the network.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Capabilities {
    /// Whether there are a [`status`] and [`changes`] at all.
    pub online: CapabilitySupport,
    pub kind: CapabilitySupport,
    pub metered: CapabilitySupport,
}

impl Capabilities {
    /// The same for everything.
    #[must_use]
    pub const fn new(support: CapabilitySupport) -> Self {
        Self {
            online: support,
            kind: support,
            metered: support,
        }
    }

    #[must_use]
    pub const fn kind(mut self, support: CapabilitySupport) -> Self {
        self.kind = support;
        self
    }

    #[must_use]
    pub const fn metered(mut self, support: CapabilitySupport) -> Self {
        self.metered = support;
        self
    }
}

/// What this system tells about the network. Everything is
/// [`Unknown`](CapabilitySupport::Unknown) before the application runs.
#[must_use]
pub fn capabilities() -> Capabilities {
    let answer = HOST.ask(|reply| NetworkRequest::Capabilities { reply });
    match pin!(answer).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(capabilities)) => capabilities,
        _ => Capabilities::default(),
    }
}

/// How the device is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Status {
    /// Whether there is a network that leads further. See the [module](self)
    /// for what this does not say.
    pub online: bool,
    /// `None` when offline, for other networks, and where the system does not
    /// tell.
    pub kind: Option<Kind>,
    /// Whether the user may pay by the amount, as with most mobile plans, so
    /// that large downloads had better wait. `None` when offline, and where
    /// the system does not tell.
    pub metered: Option<bool>,
}

impl Status {
    /// Connected, for hosts and tests.
    #[must_use]
    pub const fn online(kind: Option<Kind>, metered: Option<bool>) -> Self {
        Self {
            online: true,
            kind,
            metered,
        }
    }

    /// Without a network, for hosts and tests.
    #[must_use]
    pub const fn offline() -> Self {
        Self {
            online: false,
            kind: None,
            metered: None,
        }
    }
}

/// The network that the device prefers now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Kind {
    Wifi,
    Mobile,
    Wired,
}

/// How the device is connected now.
///
/// Answers [`DeviceError::Unsupported`] where the system does not tell, and
/// [`DeviceError::Unavailable`] where the service that knows is missing, as on
/// some Linux systems.
pub fn status() -> DeviceFuture<Status> {
    HOST.ask(|reply| NetworkRequest::Status { reply })
}

/// How the device is connected now, and again after each change.
///
/// A connection that is back within half a second counts as never lost, so
/// turning from Wi-Fi to the mobile network reports only the new kind. Ends
/// with the errors of [`status`].
///
/// ```
/// # async fn show() -> Result<(), incular_platform::device::DeviceError> {
/// let mut changes = incular_platform::network::changes();
/// while let Some(status) = changes.try_next().await? {
///     println!("{}", if status.online { "Connected" } else { "Offline" });
/// }
/// # Ok(())
/// # }
/// ```
pub fn changes() -> DeviceEvents<Status> {
    let (sender, events) = DeviceEvents::channel(8);
    HOST.send(NetworkRequest::Changes { sender });
    events
}

/// What an application asks of its host.
#[derive(Debug)]
pub enum NetworkRequest {
    /// To answer before the handler returns.
    Capabilities {
        reply: DeviceReply<Capabilities>,
    },
    Status {
        reply: DeviceReply<Status>,
    },
    /// To send the status now, and each one after it.
    Changes {
        sender: DeviceEventSender<Status>,
    },
}

static HOST: DeviceHost<NetworkRequest> = DeviceHost::new();

/// How long a change has to last.
const SETTLING: Duration = Duration::from_millis(500);

/// What the system said, and who wants to hear it.
struct Monitor(Mutex<State>);

struct State {
    /// The host watches the system.
    watches: bool,
    /// What the system said last.
    latest: Option<Status>,
    /// What the application was told last.
    told: Option<Status>,
    /// A timer runs that will compare the two.
    settles: bool,
    replies: Vec<DeviceReply<Status>>,
    listeners: Vec<Arc<DeviceEventSender<Status>>>,
}

static SYSTEM: Monitor = Monitor::new();

impl Monitor {
    const fn new() -> Self {
        Self(Mutex::new(State {
            watches: false,
            latest: None,
            told: None,
            settles: false,
            replies: Vec::new(),
            listeners: Vec::new(),
        }))
    }

    fn answer(&self, request: NetworkRequest, capabilities: Capabilities) {
        match request {
            NetworkRequest::Capabilities { reply } => reply.send(Ok(capabilities)),
            NetworkRequest::Status { reply } => {
                let told = {
                    let mut state = self.lock();
                    let Some(told) = state.told else {
                        state.replies.push(reply);
                        return;
                    };
                    told
                };
                reply.send(Ok(told));
            }
            NetworkRequest::Changes { sender } => {
                let mut state = self.lock();
                state.listeners.retain(|listener| !listener.is_abandoned());
                // Under the lock, so that no newer one comes before it.
                if let Some(told) = state.told {
                    sender.send(told);
                }
                state.listeners.push(Arc::new(sender));
            }
        }
    }

    fn tell(&self, status: Status) {
        let (replies, listeners) = {
            let mut state = self.lock();
            if state.told == Some(status) {
                return;
            }
            state.told = Some(status);
            state.listeners.retain(|listener| !listener.is_abandoned());
            (std::mem::take(&mut state.replies), state.listeners.clone())
        };
        for reply in replies {
            reply.send(Ok(status));
        }
        for listener in listeners {
            listener.send(status);
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Installs what watches the network, for shells, in place of any earlier one.
///
/// `watch` runs on the thread of the first caller who wants to know. It makes
/// the system call [`report`] with the status now and after each change, for as
/// long as the application runs.
pub fn install_host(
    capabilities: Capabilities,
    watch: impl Fn() -> Result<(), DeviceError> + Send + Sync + 'static,
) {
    HOST.install(move |request| {
        let asks = matches!(request, NetworkRequest::Capabilities { .. });
        SYSTEM.answer(request, capabilities);
        if asks || std::mem::replace(&mut SYSTEM.lock().watches, true) {
            return;
        }
        if let Err(error) = watch() {
            report_failure(&error);
        }
    });
}

/// Takes the status from the system, for hosts, from any thread. It may be the
/// same as before.
pub fn report(status: Status) {
    let is_first = {
        let mut state = SYSTEM.lock();
        state.latest = Some(status);
        let is_first = state.told.is_none();
        if !is_first && std::mem::replace(&mut state.settles, true) {
            return;
        }
        is_first
    };
    if is_first {
        return SYSTEM.tell(status);
    }
    drop(spawn(async {
        // Also when the application ends, which answers at once.
        let _ = sleep(SETTLING).await;
        let latest = {
            let mut state = SYSTEM.lock();
            state.settles = false;
            state.latest
        };
        if let Some(latest) = latest {
            SYSTEM.tell(latest);
        }
        Ok(())
    }));
}

/// Tells everyone who waits that the system will not say, for hosts that find
/// out after their `watch` returned. The next caller makes it run again.
pub fn report_failure(error: &DeviceError) {
    let (replies, listeners) = {
        let mut state = SYSTEM.lock();
        state.watches = false;
        state.latest = None;
        state.told = None;
        (
            std::mem::take(&mut state.replies),
            std::mem::take(&mut state.listeners),
        )
    };
    for reply in replies {
        reply.send(Err(error.clone()));
    }
    for listener in listeners.into_iter().filter_map(Arc::into_inner) {
        listener.fail(error.clone());
    }
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests. [`fake_status`] is enough for most.
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(NetworkRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}

/// Stands in for the system, for tests: connected as `status` says, until
/// [`FakeNetwork::set`] changes it. Make it before the application asks.
///
/// ```
/// use incular_platform::network::{self, Kind, Status};
///
/// let network = network::fake_status(Status::online(Some(Kind::Wifi), Some(false)));
/// let changes = network::changes();
/// network.set(Status::offline());
/// ```
pub fn fake_status(status: Status) -> FakeNetwork {
    let monitor = Arc::new(Monitor::new());
    monitor.tell(status);
    let answers = monitor.clone();
    let host = fake(move |request| {
        answers.answer(request, Capabilities::new(CapabilitySupport::Supported));
    });
    FakeNetwork {
        monitor,
        _host: host,
    }
}

/// A network for tests, from [`fake_status`].
#[must_use = "dropping this removes the fake"]
pub struct FakeNetwork {
    monitor: Arc<Monitor>,
    _host: FakeHost,
}

impl FakeNetwork {
    /// Changes the status at once, without waiting for it to settle.
    pub fn set(&self, status: Status) {
        self.monitor.tell(status);
    }
}

impl fmt::Debug for FakeNetwork {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FakeNetwork")
    }
}
