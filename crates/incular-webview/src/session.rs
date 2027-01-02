use crate::{Capabilities, DeviceError, DeviceEvents, Event, FileChooserId, Options, policy};
use incular_platform::device::{DeviceEventHub, DeviceReply};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

const MAX_PENDING: usize = 64;
static NEXT: AtomicU64 = AtomicU64::new(1);
type Registry = HashMap<u64, Weak<Shared>>;
fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(Mutex::default)
}
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
pub(crate) fn lookup(token: u64) -> Option<Arc<Shared>> {
    lock(registry()).get(&token)?.upgrade()
}

#[derive(serde::Serialize)]
#[serde(tag = "op", content = "value", rename_all = "snake_case")]
pub(crate) enum Command {
    LoadUrl(String),
    LoadHtml(String),
    Back,
    Forward,
    CanBack,
    CanForward,
    Reload,
    Evaluate(String),
    Cookies(String),
    SetCookie {
        url: String,
        cookie: String,
    },
    UserAgent,
    SetUserAgent(String),
    FileChooser {
        request: FileChooserId,
        uris: Option<Vec<String>>,
    },
}
impl Command {
    pub(crate) fn validate(&self, options: &Options) -> Result<(), DeviceError> {
        match self {
            Self::LoadUrl(url) => options.approve_url(url),
            Self::LoadHtml(html) if html.len() > policy::MAX_HTML => {
                Err(policy::invalid("web view HTML too large"))
            }
            Self::Evaluate(js) if !options.javascript || js.len() > policy::MAX_BODY => {
                if options.javascript {
                    Err(policy::invalid("web view script too large"))
                } else {
                    Err(DeviceError::Unsupported)
                }
            }
            Self::Cookies(url) => options.approve_url(url),
            Self::SetCookie { url, cookie } => {
                options.approve_url(url)?;
                if cookie.len() > 4096 || cookie.chars().any(char::is_control) {
                    Err(policy::invalid("invalid cookie"))
                } else {
                    Ok(())
                }
            }
            Self::SetUserAgent(agent)
                if agent.len() > 4096 || agent.chars().any(char::is_control) =>
            {
                Err(policy::invalid("invalid user agent"))
            }
            Self::FileChooser {
                uris: Some(uris), ..
            } if uris.len() > 16
                || uris.iter().any(|uri| {
                    uri.len() > policy::MAX_URL
                        || !policy::file_chooser_uri(uri)
                        || uri.chars().any(char::is_control)
                }) =>
            {
                Err(policy::invalid("invalid content URI"))
            }
            _ => Ok(()),
        }
    }
    pub(crate) fn supported(&self, c: Capabilities) -> bool {
        match self {
            Self::LoadUrl(_) | Self::LoadHtml(_) => c.load,
            Self::Back | Self::Forward | Self::CanBack | Self::CanForward => c.history,
            Self::Reload => c.reload,
            Self::Evaluate(_) => c.javascript,
            Self::Cookies(_) | Self::SetCookie { .. } => c.cookies,
            Self::UserAgent | Self::SetUserAgent(_) => c.user_agent,
            Self::FileChooser { .. } => c.file_chooser,
        }
    }
}

pub(crate) enum Reply {
    Unit(DeviceReply<()>),
    Bool(DeviceReply<bool>),
    Text(DeviceReply<String>),
}
impl Reply {
    pub(crate) fn failure(self, error: DeviceError) {
        self.finish(Err(error));
    }
    pub(crate) fn finish(self, result: Result<Value, DeviceError>) {
        match self {
            Self::Unit(reply) => reply.send(result.and_then(|v| {
                v.is_null()
                    .then_some(())
                    .ok_or_else(|| policy::invalid("invalid native web view reply"))
            })),
            Self::Bool(reply) => reply.send(result.and_then(|v| {
                v.as_bool()
                    .ok_or_else(|| policy::invalid("invalid native web view reply"))
            })),
            Self::Text(reply) => reply.send(result.and_then(|v| {
                v.as_str()
                    .filter(|v| v.len() <= policy::MAX_BODY)
                    .map(str::to_owned)
                    .ok_or_else(|| policy::invalid("invalid native web view reply"))
            })),
        }
    }
}
struct Live {
    generation: u64,
    capabilities: Capabilities,
    disposed: bool,
    next_request: u64,
    pending: HashMap<u64, Reply>,
}

pub(crate) struct Shared {
    pub(crate) token: u64,
    pub(crate) options: Options,
    live: Mutex<Live>,
    events: Mutex<Option<Arc<DeviceEventHub<Event>>>>,
}
impl Shared {
    pub(crate) fn new(options: Options) -> Arc<Self> {
        let token = NEXT.fetch_add(1, Ordering::Relaxed);
        let shared = Arc::new(Self {
            token,
            options,
            live: Mutex::new(Live {
                generation: 0,
                capabilities: Capabilities::default(),
                disposed: false,
                next_request: 0,
                pending: HashMap::new(),
            }),
            events: Mutex::new(Some(Arc::new(DeviceEventHub::new()))),
        });
        lock(registry()).insert(token, Arc::downgrade(&shared));
        shared
    }
    /// Binds exactly one mounted native instance. A disposed, already
    /// bound or reused controller cannot pick up another view's callbacks.
    pub(crate) fn begin(&self, capabilities: Capabilities) -> Option<u64> {
        let generation = {
            let mut live = lock(&self.live);
            if live.disposed || live.capabilities.load || !capabilities.load {
                return None;
            }
            live.generation = live.generation.checked_add(1)?;
            live.capabilities = capabilities;
            live.generation
        };
        Some(generation)
    }
    pub(crate) fn ready(&self, generation: u64) {
        self.event(generation, Event::Ready(self.capabilities()));
    }
    pub(crate) fn current(&self, generation: u64) -> bool {
        let live = lock(&self.live);
        !live.disposed && live.capabilities.load && live.generation == generation
    }
    pub(crate) fn capabilities(&self) -> Capabilities {
        lock(&self.live).capabilities
    }
    pub(crate) fn events(&self) -> DeviceEvents<Event> {
        let events = lock(&self.events).clone();
        events.map_or_else(
            || DeviceEvents::failed(DeviceError::Stopped),
            |events| events.subscribe(32),
        )
    }
    pub(crate) fn request(&self, command: &Command, reply: Reply) -> Option<(u64, u64)> {
        let mut live = lock(&self.live);
        let failure = if live.disposed {
            Some(DeviceError::Stopped)
        } else if !live.capabilities.load
            || matches!(command, Command::FileChooser {request,..} if request.generation != live.generation)
        {
            Some(DeviceError::Unavailable)
        } else if !command.supported(live.capabilities) {
            Some(DeviceError::Unsupported)
        } else if live.pending.len() >= MAX_PENDING {
            Some(DeviceError::Busy)
        } else {
            None
        };
        if let Some(error) = failure {
            drop(live);
            reply.failure(error);
            return None;
        }
        let id = live.next_request;
        let Some(next) = id.checked_add(1) else {
            drop(live);
            reply.failure(DeviceError::Unavailable);
            return None;
        };
        live.next_request = next;
        live.pending.insert(id, reply);
        Some((live.generation, id))
    }
    pub(crate) fn complete(
        &self,
        generation: u64,
        request: u64,
        result: Result<Value, DeviceError>,
    ) {
        let reply = {
            let mut live = lock(&self.live);
            if live.disposed || live.generation != generation || !live.capabilities.load {
                return;
            }
            live.pending.remove(&request)
        };
        if let Some(reply) = reply {
            reply.finish(result);
        }
    }
    pub(crate) fn event(&self, generation: u64, event: Event) {
        if self.current(generation) {
            self.send(&event);
        }
    }
    fn send(&self, event: &Event) {
        let listeners = lock(&self.events).clone();
        if let Some(listeners) = listeners {
            listeners.send(event);
        }
    }
    /// Native adapters must provide the real frame origin, rather than a
    /// string supplied by the page.
    pub(crate) fn message(&self, generation: u64, origin: &str, main_frame: bool, body: String) {
        if let Some(origin) = self.options.accepts_message(origin, main_frame, &body) {
            self.event(generation, Event::Message { origin, body });
        }
    }
    pub(crate) fn navigation(&self, generation: u64, started: bool, url: String) {
        // No opaque or credential-bearing URL is delivered as a navigation event.
        if policy::http_url(&url).is_ok() {
            self.event(
                generation,
                if started {
                    Event::NavigationStarted(url)
                } else {
                    Event::NavigationFinished(url)
                },
            );
        }
    }
    pub(crate) fn close(&self, generation: u64) {
        let pending = {
            let mut live = lock(&self.live);
            if live.generation != generation || !live.capabilities.load {
                return;
            }
            live.capabilities = Capabilities::default();
            std::mem::take(&mut live.pending)
        };
        self.send(&Event::Closed);
        drop(pending); // Stopped for every unresolved DeviceReply.
    }
    pub(crate) fn dispose(&self) {
        let (was_open, pending) = {
            let mut live = lock(&self.live);
            if live.disposed {
                return;
            }
            live.disposed = true;
            let was_open = live.capabilities.load;
            live.capabilities = Capabilities::default();
            (was_open, std::mem::take(&mut live.pending))
        };
        lock(registry()).remove(&self.token);
        let listeners = lock(&self.events).take();
        if was_open && let Some(listeners) = listeners.as_ref() {
            listeners.send(&Event::Closed);
        }
        drop(listeners);
        drop(pending);
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.dispose();
    }
}

#[cfg(test)]
#[path = "../tests/unit/session.rs"]
mod tests;
