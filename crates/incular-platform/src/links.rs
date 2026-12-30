//! Links that open the app, and links the app opens elsewhere, with the same
//! calls on every platform.
//!
//! `[links]` in `Incular.toml` declares which addresses open the app. A
//! mounted `Router` follows them by itself; [`incoming`] is for everything
//! else.
//!
//! **Anyone can make a link.** Check what one holds as you would any input
//! from outside, and ask the user before it changes, sends or deletes
//! anything.

use crate::{
    CapabilitySupport,
    device::{
        DeviceError, DeviceEventHub, DeviceEventSender, DeviceEvents, DeviceFuture, DeviceHost,
        DeviceReply, FakeHost,
    },
};
use std::{
    ffi::OsString,
    fmt::Write as _,
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

pub use url::Url;

/// What this system can do with links.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Capabilities {
    /// Whether [`open`] works. Browsers want a click for it.
    pub open: CapabilitySupport,
    /// Whether [`incoming`] reports links.
    pub incoming: CapabilitySupport,
}

impl Capabilities {
    #[must_use]
    pub const fn new(open: CapabilitySupport, incoming: CapabilitySupport) -> Self {
        Self { open, incoming }
    }
}

/// What this system can do with links. Everything is
/// [`Unknown`](CapabilitySupport::Unknown) before the application runs.
#[must_use]
pub fn capabilities() -> Capabilities {
    let answer = HOST.ask(|reply| LinkRequest::Capabilities { reply });
    match pin!(answer).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(capabilities)) => capabilities,
        _ => Capabilities::default(),
    }
}

/// Opens an address in the app the user has for it: `https` in the browser,
/// `mailto` in the mail app, and other schemes in the app that declares them.
///
/// ```
/// # let _ =
/// incular_platform::links::open("https://example.com");
/// ```
///
/// Answers when the system took the address, or:
///
/// - [`DeviceError::Unavailable`] when no app opens it. A browser and some
///   Linux desktops do not tell.
/// - [`DeviceError::NeedsUserGesture`] when a browser gets the call outside a
///   click handler.
/// - [`DeviceError::Unsupported`] for addresses that hold or name a file or a
///   script, such as `file:` and `javascript:`. The system could run them.
/// - [`DeviceError::Platform`] when `address` is not a whole address.
///
/// Other schemes start other apps. If the address comes from outside, check
/// [its scheme](Url::scheme) first.
pub fn open(address: impl AsRef<str>) -> DeviceFuture<()> {
    let address = address.as_ref();
    match Url::parse(address) {
        Ok(url) if is_link(&url) => HOST.ask(|reply| LinkRequest::Open { url, reply }),
        Ok(_) => DeviceFuture::ready(Err(DeviceError::Unsupported)),
        Err(error) => DeviceFuture::ready(Err(DeviceError::Platform {
            code: 0,
            message: format!("{address:?} is not an address like \"https://example.com\": {error}"),
        })),
    }
}

/// `url` as RFC 3986 spells it, for hosts whose system wants that. Browsers, and
/// [`Url`] with them, leave some characters as they are, such as `[` and `|`.
/// Apple's `NSURL` refuses those, or encodes the whole address once more.
#[must_use]
pub fn to_rfc3986(url: &Url) -> String {
    // The brackets of an IPv6 address stay.
    let (mut address, rest) = (
        url[..url::Position::BeforePath].to_owned(),
        &url[url::Position::BeforePath..],
    );
    let mut in_fragment = false;
    for (index, character) in rest.char_indices() {
        let is_escape = || {
            let digits = rest.as_bytes().get(index + 1..index + 3);
            digits.is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
        };
        let is_allowed = match character {
            '%' => is_escape(),
            '#' => !std::mem::replace(&mut in_fragment, true),
            ' ' | '"' | '<' | '>' | '[' | '\\' | ']' | '^' | '`' | '{' | '|' | '}' => false,
            _ => true,
        };
        if is_allowed {
            address.push(character);
        } else {
            // All of them are ASCII. Writing to a `String` can't fail.
            let _ = write!(address, "%{:02X}", u32::from(character));
        }
    }
    address
}

/// How many links wait for a slow reader; a person opens them one by one.
const QUEUE: usize = 16;

/// The links that open the app, from the one that started it on. In a browser
/// that is the page's address, and the only one.
///
/// Links that come while nobody listens wait for the next call. Everyone who
/// listens gets the ones after.
///
/// ```
/// use incular_platform::links;
///
/// # async fn listen() -> Result<(), incular_platform::device::DeviceError> {
/// let mut links = links::incoming();
/// while let Some(link) = links.try_next().await? {
///     if link.scheme() == "notes" {
///         println!("open the note {:?}", link.host_str());
///     }
/// }
/// # Ok(())
/// # }
/// ```
pub fn incoming() -> DeviceEvents<Url> {
    let (sender, events) = DeviceEvents::channel(QUEUE);
    HOST.send(LinkRequest::Incoming { sender });
    events
}

/// What an application asks of its host.
#[derive(Debug)]
pub enum LinkRequest {
    /// To answer before the handler returns.
    Capabilities {
        reply: DeviceReply<Capabilities>,
    },
    Open {
        url: Url,
        reply: DeviceReply<()>,
    },
    /// The app listens until it drops its end.
    Incoming {
        sender: DeviceEventSender<Url>,
    },
}

static HOST: DeviceHost<LinkRequest> = DeviceHost::new();

static INCOMING: DeviceEventHub<Url> = DeviceEventHub::keeping_unheard(QUEUE);

/// Installs what opens addresses, for shells, in place of any earlier one.
/// `open` runs on the thread of each caller.
pub fn install_host(
    capabilities: Capabilities,
    open: impl Fn(Url, DeviceReply<()>) + Send + Sync + 'static,
) {
    HOST.install(move |request| match request {
        LinkRequest::Capabilities { reply } => reply.send(Ok(capabilities)),
        LinkRequest::Open { url, reply } => open(url, reply),
        LinkRequest::Incoming { sender } => INCOMING.add(sender),
    });
}

/// Hands a link to everyone who listens to [`incoming`], for hosts. Files are
/// not links and are left out.
pub fn deliver(url: &Url) {
    if is_link(url) {
        INCOMING.send(url);
    }
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests.
///
/// ```
/// use incular_platform::links::{self, LinkRequest, Url};
///
/// let _links = links::fake(|request| match request {
///     LinkRequest::Capabilities { reply } => reply.send(Ok(links::Capabilities::default())),
///     LinkRequest::Open { reply, .. } => reply.send(Ok(())),
///     // The app starts from this link.
///     LinkRequest::Incoming { sender } => {
///         sender.send(Url::parse("notes://today").expect("an address"));
///     }
/// });
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(LinkRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}

/// Whether `url` is an address to follow, rather than a file, or something
/// that a system or browser would run.
#[must_use]
pub fn is_link(url: &Url) -> bool {
    let scheme = url.scheme();
    // Windows paths such as `C:\app.exe` parse as addresses too.
    scheme.len() > 1
        && !matches!(
            scheme,
            "blob" | "content" | "data" | "file" | "javascript" | "shell" | "vbscript"
        )
}

/// The schemes an app declares under `[links]`, for systems that hand links
/// over as a command line argument: Windows and Linux.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclaredLinks {
    app_id: String,
    schemes: Vec<String>,
}

impl DeclaredLinks {
    /// Reads what `cargo incular` passes to the build as `INCULAR_LINKS`: the
    /// app's id and its schemes, with spaces between them. `None` if there are
    /// no schemes.
    #[must_use]
    pub fn parse(declared: &str) -> Option<Self> {
        let mut words = declared.split_ascii_whitespace().map(str::to_owned);
        let app_id = words.next()?;
        let schemes: Vec<_> = words.collect();
        (!schemes.is_empty()).then_some(Self { app_id, schemes })
    }

    #[must_use]
    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    #[must_use]
    pub fn schemes(&self) -> &[String] {
        &self.schemes
    }

    /// The link the system started the app with. It is the only argument then:
    /// a crafted link that breaks out of its quotes on Windows leaves more, and
    /// is ignored.
    #[must_use]
    pub fn launch_link(&self, arguments: &[OsString]) -> Option<Url> {
        let [argument] = arguments else { return None };
        let url = Url::parse(argument.to_str()?).ok()?;
        let declared = self.schemes.iter().any(|scheme| scheme == url.scheme());
        (declared && is_link(&url)).then_some(url)
    }
}
