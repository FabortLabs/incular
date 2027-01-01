//! Updates an installed app from a signed feed, and puts the old version back
//! when the new one does not start.
//!
//! `cargo incular package` makes the installers, with the address of the feed
//! and the public key from `[updates]` in `Incular.toml` inside. The app needs
//! no other setup:
//!
//! ```no_run
//! use incular_updater::{self as updates, UpdateError};
//!
//! fn main() {
//!     // First, so that it runs even when the rest of the app cannot.
//!     updates::start();
//!     // … make and run the application …
//! }
//!
//! async fn update() -> Result<(), UpdateError> {
//!     if let Some(update) = updates::check().await? {
//!         println!("{} is out: {}", update.version(), update.notes());
//!         update.install().await?;
//!         updates::restart();
//!     }
//!     Ok(())
//! }
//! ```
//!
//! An app from a store, from Flatpak or in a browser is updated there, and
//! [`check`] answers [`UpdateError::UpdatedElsewhere`]. [`updated_by`] says so
//! without asking, to leave the button out.
//!
//! The functions need no context and may be called from any thread. The work
//! of [`check`] and the rest runs once the application does.

mod answer;
#[cfg_attr(
    any(target_os = "linux", target_os = "macos", target_os = "windows"),
    path = "desktop/mod.rs"
)]
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", target_os = "windows")),
    path = "elsewhere.rs"
)]
mod system;

pub use answer::{InstallReply, Installation, UpdateFuture, UpdateReply};

use incular_platform::device::{DeviceError, DeviceHost, FakeHost};
use std::{
    path::PathBuf,
    sync::{Arc, Once},
};

/// Why there was no update.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum UpdateError {
    /// Someone else updates this copy of the app.
    #[error("this copy of the app is updated by {0}")]
    UpdatedElsewhere(UpdatedBy),
    /// `Incular.toml` had no `[updates]` when the app was packaged.
    #[error("the app was packaged without [updates] in Incular.toml")]
    NotConfigured,
    /// The feed or the package could not be downloaded.
    #[error("the download failed: {0}")]
    Download(String),
    /// What was downloaded is not what the app's maker signed. Nothing was
    /// installed.
    #[error("the update was refused: {0}")]
    Refused(String),
    /// The user may not change the installed app: it belongs to an
    /// administrator, or runs from a disk image.
    #[error("the app may not replace {}", .0.display())]
    ReadOnly(PathBuf),
    /// [`roll_back`] has no earlier version to return to.
    #[error("there is no earlier version to return to")]
    NoEarlierVersion,
    /// The system could not install it. The app is as it was.
    #[error("the update could not be installed: {0}")]
    Install(String),
    /// [`DeviceError::Busy`] says that another update is under way.
    #[error(transparent)]
    Device(#[from] DeviceError),
}

/// Who brings new versions of this copy of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum UpdatedBy {
    /// The app itself, with this API.
    App,
    /// Flatpak, from the remote it was installed from.
    Flatpak,
    /// The store it came from.
    Store,
    /// The browser, when it loads the page again.
    Browser,
    /// Nobody: no package holds this build, such as one from `cargo incular
    /// run`, or `Incular.toml` had no `[updates]`.
    Nobody,
}

impl std::fmt::Display for UpdatedBy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::App => "itself",
            Self::Flatpak => "Flatpak",
            Self::Store => "its store",
            Self::Browser => "the browser",
            Self::Nobody => "nobody: it is not from a package with [updates]",
        })
    }
}

/// Who updates this copy of the app. Asks nobody.
#[must_use]
pub fn updated_by() -> UpdatedBy {
    system::updated_by()
}

/// What [`start`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Started {
    /// The same version as last time.
    #[default]
    Normally,
    /// This is the first start after an update.
    Updated { from: String },
    /// The version named here did not start, or the user left it with
    /// [`roll_back`]. This is the one before it. Tell the user. [`check`]
    /// waits for a version after the one named here.
    RolledBack { from: String },
    /// The system refused to install the waiting update. The app is as it was.
    UpdateFailed { reason: String },
}

/// Call this first in `main`. After an update that failed to start twice, it
/// puts the previous version back and starts that instead of returning. On
/// Windows it also installs an update that the last run left waiting.
///
/// A start has failed when the app crashed, or was ended from outside, before
/// [`confirm`]. That happens by itself after ten seconds, and when the user
/// quits the app. A program that leaves `main` without running an application,
/// as for `--version`, does so before `start` or calls [`confirm`].
///
/// On Windows this ends the process when an installation is under way, which
/// starts the app when it is done. While other copies of the app run, an update
/// waits. Later calls return the first one's answer.
pub fn start() -> Started {
    system::start()
}

/// Says that this version works, so that [`start`] keeps it. Call it only to be
/// earlier or stricter than the ten seconds after which [`start`] does.
pub fn confirm() {
    system::confirm();
}

/// The version of the installed package, such as `1.2.0`. `None` when the app
/// was not started from one that it updates.
#[must_use]
pub fn current_version() -> Option<String> {
    system::current_version()
}

/// A newer version of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    version: String,
    notes: String,
    size: u64,
    source: Option<Arc<system::Source>>,
}

impl Update {
    /// For a [`fake`].
    #[must_use]
    pub fn new(version: impl Into<String>, notes: impl Into<String>, size: u64) -> Self {
        Self {
            version: version.into(),
            notes: notes.into(),
            size,
            source: None,
        }
    }

    /// Such as `1.2.0`.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.version
    }

    /// What is new, as the app's maker wrote it.
    #[must_use]
    pub fn notes(&self) -> &str {
        &self.notes
    }

    /// How many bytes [`install`](Self::install) downloads.
    #[must_use]
    pub const fn size(&self) -> u64 {
        self.size
    }

    /// Downloads and checks the package, then puts it in the place of this
    /// version, which goes on running until [`restart`] or until the user
    /// closes it.
    ///
    /// On Windows the package is installed once every copy of the app has ended.
    ///
    /// Dropping the result stops the download.
    pub fn install(&self) -> Installation {
        let (reply, installation) = Installation::channel();
        host().send(UpdateRequest::Install {
            update: self.clone(),
            reply,
        });
        installation
    }
}

/// How far [`Update::install`] is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// Bytes so far.
    pub downloaded: u64,
    /// Bytes in all.
    pub total: u64,
}

impl Progress {
    /// From 0 to 1.
    #[must_use]
    #[expect(clippy::cast_precision_loss, reason = "a progress bar needs no more")]
    pub fn fraction(self) -> f32 {
        if self.total == 0 {
            0.
        } else {
            (self.downloaded as f64 / self.total as f64) as f32
        }
    }
}

/// Asks the feed for a version after this one.
pub fn check() -> UpdateFuture<Option<Update>> {
    ask(|reply| UpdateRequest::Check { reply })
}

/// Goes back to the version before the last update, from the next start on.
/// Follow it with [`restart`]. [`check`] then waits for a version after this
/// one. The version before has to read what this one saved.
pub fn roll_back() -> UpdateFuture<()> {
    ask(|reply| UpdateRequest::RollBack { reply })
}

/// Quits the app as the user would, and starts the installed version. When the
/// app is still open a minute later, for example to ask about unsaved work, it
/// stays, and the new version comes with the next start.
pub fn restart() {
    host().send(UpdateRequest::Restart);
}

/// What an application asks for, or a [`fake`] answers.
#[derive(Debug)]
#[non_exhaustive]
pub enum UpdateRequest {
    Check { reply: UpdateReply<Option<Update>> },
    Install { update: Update, reply: InstallReply },
    RollBack { reply: UpdateReply<()> },
    Restart,
}

static HOST: DeviceHost<UpdateRequest> = DeviceHost::new();

fn host() -> &'static DeviceHost<UpdateRequest> {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| HOST.install(system::answer));
    &HOST
}

fn ask<T>(request: impl FnOnce(UpdateReply<T>) -> UpdateRequest) -> UpdateFuture<T> {
    let (reply, answer) = UpdateFuture::channel();
    host().send(request(reply));
    answer
}

/// Lets `handler` answer in place of the feed and the system until the result
/// is dropped, for tests.
///
/// ```
/// use incular_updater::{self as updates, Update, UpdateRequest};
///
/// let _newer = updates::fake(|request| {
///     if let UpdateRequest::Check { reply } = request {
///         reply.send(Ok(Some(Update::new("2.0.0", "Faster.", 4_000_000))));
///     }
/// });
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(UpdateRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
