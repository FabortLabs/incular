//! The short list of actions behind the app's icon: what a long press shows on
//! a phone, and a right click in the taskbar or the Dock.
//!
//! Each one opens a link, which arrives like any other: a mounted `Router`
//! follows it, and [`links::incoming`](crate::links::incoming) reports it.
//!
//! `[[shortcuts]]` in `Incular.toml` declares those that never change. They
//! are there before the app first runs, and stay above the ones that [`set`]
//! adds.

use crate::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost},
    links::is_link,
};
use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};
use url::Url;

/// What this system can do with shortcuts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Capabilities {
    /// Whether [`set`] works. Linux and browsers show declared shortcuts only.
    pub set: CapabilitySupport,
}

impl Capabilities {
    #[must_use]
    pub const fn new(set: CapabilitySupport) -> Self {
        Self { set }
    }
}

/// What this system can do with shortcuts. Everything is
/// [`Unknown`](CapabilitySupport::Unknown) before the application runs.
#[must_use]
pub fn capabilities() -> Capabilities {
    let answer = HOST.ask(|reply| IconShortcutRequest::Capabilities { reply });
    match pin!(answer).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(capabilities)) => capabilities,
        _ => Capabilities::default(),
    }
}

/// An action behind the app's icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    title: String,
    link: String,
}

impl Shortcut {
    /// `link` is a whole address, such as `notes://new`. On Windows its scheme
    /// has to be one of `[links]` in `Incular.toml`.
    pub fn new(title: impl Into<String>, link: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            link: link.into(),
        }
    }

    fn check(self) -> Result<Item, DeviceError> {
        let invalid = |message| Err(DeviceError::Platform { code: 0, message });
        if self.title.trim().is_empty() || self.title.contains(char::is_control) {
            return invalid(format!(
                "a shortcut needs a title of one line, not {:?}",
                self.title
            ));
        }
        match Url::parse(&self.link) {
            Ok(link) if is_link(&link) => Ok(Item {
                title: self.title,
                link,
            }),
            Ok(_) => Err(DeviceError::Unsupported),
            Err(error) => invalid(format!(
                "{:?} is not an address like \"notes://new\": {error}",
                self.link
            )),
        }
    }
}

/// Shows `shortcuts` behind the app's icon, below the declared ones and in place
/// of those from an earlier call. An empty list takes them away.
///
/// ```
/// use incular_platform::icon_shortcuts::{self, Shortcut};
///
/// # let _ =
/// icon_shortcuts::set([
///     Shortcut::new("Groceries", "notes://open/groceries"),
///     Shortcut::new("Packing list", "notes://open/packing"),
/// ]);
/// ```
///
/// Call it at each start: some systems keep them when the app ends, and others
/// do not. Most show about four in all, so put the best first.
///
/// Answers [`DeviceError::Unsupported`] on Linux and in browsers, and for links
/// that name a file or a script, such as `file:` and `javascript:`. It answers
/// [`DeviceError::Platform`] for an empty title or an address that is not whole.
pub fn set(shortcuts: impl IntoIterator<Item = Shortcut>) -> DeviceFuture<()> {
    match shortcuts.into_iter().map(Shortcut::check).collect() {
        Ok(items) => HOST.ask(|reply| IconShortcutRequest::Set { items, reply }),
        Err(error) => DeviceFuture::ready(Err(error)),
    }
}

/// A checked [`Shortcut`], for hosts.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Item {
    pub title: String,
    pub link: Url,
}

impl Item {
    /// Reads what `cargo incular` passes to the build as `INCULAR_SHORTCUTS`,
    /// for systems where the app itself adds the declared ones: a line for each,
    /// with its link, a space and its title.
    #[must_use]
    pub fn parse_declared(declared: &str) -> Vec<Self> {
        declared
            .lines()
            .filter_map(|line| line.split_once(' '))
            .filter_map(|(link, title)| Shortcut::new(title, link).check().ok())
            .collect()
    }
}

/// What an application asks of its host.
#[derive(Debug)]
pub enum IconShortcutRequest {
    /// To answer before the handler returns.
    Capabilities { reply: DeviceReply<Capabilities> },
    /// In place of those from earlier calls, and after the declared ones.
    Set {
        items: Vec<Item>,
        reply: DeviceReply<()>,
    },
}

static HOST: DeviceHost<IconShortcutRequest> = DeviceHost::new();

/// Installs what shows shortcuts, for shells, in place of any earlier one.
/// `set` runs on the thread of each caller.
pub fn install_host(
    capabilities: Capabilities,
    set: impl Fn(Vec<Item>, DeviceReply<()>) + Send + Sync + 'static,
) {
    HOST.install(move |request| match request {
        IconShortcutRequest::Capabilities { reply } => reply.send(Ok(capabilities)),
        IconShortcutRequest::Set { items, reply } => set(items, reply),
    });
}

/// Installs a host for systems that can't change shortcuts.
pub fn install_unsupported() {
    install_host(
        Capabilities::new(CapabilitySupport::Unsupported),
        |_, reply| reply.send(Err(DeviceError::Unsupported)),
    );
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests.
///
/// ```
/// use incular_platform::icon_shortcuts::{self, IconShortcutRequest};
///
/// let _shortcuts = icon_shortcuts::fake(|request| {
///     if let IconShortcutRequest::Set { items, reply } = request {
///         assert!(items.len() <= 4);
///         reply.send(Ok(()));
///     }
/// });
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(IconShortcutRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
