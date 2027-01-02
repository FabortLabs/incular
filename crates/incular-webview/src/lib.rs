//! Opt-in web content in an Incular native view. Nothing is installed until
//! a controller is created and its view is mounted.
#[cfg_attr(
    not(any(
        test,
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_arch = "wasm32"
    )),
    allow(
        dead_code,
        reason = "native policy is shared with supported target adapters"
    )
)]
mod policy;
#[cfg_attr(
    not(any(
        test,
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_arch = "wasm32"
    )),
    allow(dead_code, reason = "unsupported host has no native session")
)]
mod session;

pub use incular_platform::device::{DeviceError, DeviceEvents, DeviceFuture};
pub use policy::{NavigationPolicy, Options, Origin};
use session::{Command, Reply, Shared};

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(any(target_os = "macos", target_os = "ios"), path = "apple.rs")]
#[cfg_attr(target_arch = "wasm32", path = "web.rs")]
#[cfg_attr(
    not(any(
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_arch = "wasm32"
    )),
    path = "unsupported.rs"
)]
mod system;

use incular_widgets::Widget;
use std::{rc::Rc, sync::Arc};

/// Methods may additionally return Unsupported for a particular provider,
/// frame origin or OS version even if the capability is available in general.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Capabilities {
    pub load: bool,
    pub history: bool,
    pub reload: bool,
    pub javascript: bool,
    pub messages: bool,
    /// Supports native main-frame navigation filtering callbacks.
    /// Not a request firewall: some Android navigations (e.g. form POST)
    /// may start a request before the host can stop the navigation.
    /// Browser iframe navigation is not interceptable cross-origin.
    pub navigation_policy: bool,
    pub cookies: bool,
    pub user_agent: bool,
    /// The native host can report a download request, not silently download.
    pub download_requests: bool,
    pub file_chooser: bool,
}

/// The individual native file chooser request. A late answer cannot select
/// files for a different prompt after navigation or remount.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct FileChooserId {
    generation: u64,
    serial: u64,
}

/// App-owned observations, not instructions from a webpage. Messages are
/// untrusted strings, delivered only from explicitly allowed main-frame
/// origins. The bounded event stream is not a history or a durable log.
#[derive(Clone, PartialEq, Eq)]
pub enum Event {
    Ready(Capabilities),
    NavigationStarted(String),
    NavigationFinished(String),
    NavigationBlocked,
    NavigationFailed,
    Message {
        origin: Origin,
        body: String,
    },
    DownloadRequested {
        url: String,
        mime_type: String,
    },
    FileChooserRequested {
        request: FileChooserId,
        accept_types: Vec<String>,
        multiple: bool,
    },
    Closed,
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready(c) => f.debug_tuple("Ready").field(c).finish(),
            Self::NavigationStarted(_) => f.write_str("NavigationStarted"),
            Self::NavigationFinished(_) => f.write_str("NavigationFinished"),
            Self::NavigationBlocked => f.write_str("NavigationBlocked"),
            Self::NavigationFailed => f.write_str("NavigationFailed"),
            Self::Message { .. } => f.write_str("Message"),
            Self::DownloadRequested { .. } => f.write_str("DownloadRequested"),
            Self::FileChooserRequested { .. } => f.write_str("FileChooserRequested"),
            Self::Closed => f.write_str("Closed"),
        }
    }
}

/// One mounted web view. Own on the UI thread; clones refer to the same view.
/// Retain the controller while using its widget. Methods before Ready fail
/// with Unavailable, rather than silently queueing a future navigation.
#[derive(Clone)]
pub struct WebViewController(Rc<Controller>);
struct Controller {
    shared: Arc<Shared>,
    widget: Widget,
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.shared.dispose();
        system::dispose(self.shared.token);
    }
}

impl WebViewController {
    pub fn new(options: Options) -> Result<Self, DeviceError> {
        options.validate()?;
        let shared = Shared::new(options);
        let widget = system::widget(&shared)?;
        Ok(Self(Rc::new(Controller { shared, widget })))
    }

    /// Mount at most one copy of this widget at a time.
    #[must_use]
    pub fn widget(&self) -> Widget {
        self.0.widget.clone()
    }

    #[must_use]
    pub fn capabilities(&self) -> Capabilities {
        self.0.shared.capabilities()
    }

    pub fn events(&self) -> DeviceEvents<Event> {
        self.0.shared.events()
    }

    pub fn dispose(&self) {
        self.0.shared.dispose();
        system::dispose(self.0.shared.token);
    }

    fn command(&self, command: Command, reply: Reply) {
        let shared = &self.0.shared;
        if let Err(error) = command.validate(&shared.options) {
            reply.failure(error);
            return;
        }
        system::execute(shared, command, reply);
    }
    fn unit(&self, command: Command) -> DeviceFuture<()> {
        let (reply, future) = DeviceFuture::channel();
        self.command(command, Reply::Unit(reply));
        future
    }
    fn text(&self, command: Command) -> DeviceFuture<String> {
        let (reply, future) = DeviceFuture::channel();
        self.command(command, Reply::Text(reply));
        future
    }
    fn boolean(&self, command: Command) -> DeviceFuture<bool> {
        let (reply, future) = DeviceFuture::channel();
        self.command(command, Reply::Bool(reply));
        future
    }

    pub fn load_url(&self, url: impl Into<String>) -> DeviceFuture<()> {
        self.unit(Command::LoadUrl(url.into()))
    }
    /// Loads HTML with no application-controlled HTTP origin.
    pub fn load_html(&self, html: impl Into<String>) -> DeviceFuture<()> {
        self.unit(Command::LoadHtml(html.into()))
    }
    pub fn go_back(&self) -> DeviceFuture<()> {
        self.unit(Command::Back)
    }
    pub fn go_forward(&self) -> DeviceFuture<()> {
        self.unit(Command::Forward)
    }
    pub fn can_go_back(&self) -> DeviceFuture<bool> {
        self.boolean(Command::CanBack)
    }
    pub fn can_go_forward(&self) -> DeviceFuture<bool> {
        self.boolean(Command::CanForward)
    }
    pub fn reload(&self) -> DeviceFuture<()> {
        self.unit(Command::Reload)
    }
    /// Returns a JSON text representation of the JavaScript result, not a
    /// platform-specific object. No evaluation is possible into another
    /// origin from an iframe. JavaScript must be enabled explicitly.
    pub fn evaluate_javascript(&self, source: impl Into<String>) -> DeviceFuture<String> {
        self.text(Command::Evaluate(source.into()))
    }
    pub fn cookies(&self, url: impl Into<String>) -> DeviceFuture<String> {
        self.text(Command::Cookies(url.into()))
    }
    pub fn set_cookie(
        &self,
        url: impl Into<String>,
        cookie: impl Into<String>,
    ) -> DeviceFuture<()> {
        self.unit(Command::SetCookie {
            url: url.into(),
            cookie: cookie.into(),
        })
    }
    pub fn user_agent(&self) -> DeviceFuture<String> {
        self.text(Command::UserAgent)
    }
    pub fn set_user_agent(&self, value: impl Into<String>) -> DeviceFuture<()> {
        self.unit(Command::SetUserAgent(value.into()))
    }
    /// Answer exactly this native chooser event with user-authorized content
    /// URIs on Android or local file URLs on Apple, or None to cancel.
    /// Unsupported on hosts without that callback.
    pub fn respond_to_file_chooser(
        &self,
        request: FileChooserId,
        uris: Option<Vec<String>>,
    ) -> DeviceFuture<()> {
        self.unit(Command::FileChooser { request, uris })
    }
}
