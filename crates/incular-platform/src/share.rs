//! Opens the system's share sheet with text, a link or files, for the user to
//! send to another app or person. This only sends; it receives nothing that
//! others share.

use crate::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceHost, DeviceReply, FakeHost},
    files::FileHandle,
    links::is_link,
};
use std::{
    fs,
    future::Future,
    io,
    path::{Path, PathBuf},
    pin::pin,
    sync::atomic::{AtomicU64, Ordering},
    task::{Context, Poll, Waker},
    time::Duration,
};

pub use url::Url;

/// What this system can share.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Capabilities {
    /// Whether text and links can be shared.
    pub text: CapabilitySupport,
    /// Whether files can be shared. Browsers take only some types, such as
    /// pictures and PDFs.
    pub files: CapabilitySupport,
}

impl Capabilities {
    #[must_use]
    pub const fn new(text: CapabilitySupport, files: CapabilitySupport) -> Self {
        Self { text, files }
    }
}

/// What this system can share. Everything is
/// [`Unknown`](CapabilitySupport::Unknown) before the application runs.
#[must_use]
pub fn capabilities() -> Capabilities {
    let answer = HOST.ask(|reply| ShareRequest::Capabilities { reply });
    match pin!(answer).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(capabilities)) => capabilities,
        _ => Capabilities::default(),
    }
}

/// What to share. Any mix of text, a link and files is fine, but the app that
/// the user picks may take only a part of it.
///
/// ```
/// use incular_platform::{files::FileHandle, share::Share};
///
/// let ticket = FileHandle::from_bytes("ticket.pdf", *b"%PDF-1.7 ...");
/// # let _ =
/// Share::new()
///     .title("Your ticket")
///     .text("See you on Friday!")
///     .link("https://example.com/event")
///     .file(ticket)
///     .send();
/// ```
#[derive(Clone, Debug, Default)]
#[must_use = "nothing opens before `send`"]
pub struct Share {
    title: Option<String>,
    text: Option<String>,
    link: Option<String>,
    files: Vec<FileHandle>,
}

impl Share {
    pub const fn new() -> Self {
        Self {
            title: None,
            text: None,
            link: None,
            files: Vec::new(),
        }
    }

    /// A name for all of it. Mail apps take it as the subject, and some share
    /// sheets show it.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// A whole address, such as `https://example.com`.
    pub fn link(mut self, address: impl AsRef<str>) -> Self {
        self.link = Some(address.as_ref().to_owned());
        self
    }

    /// Adds a file: one from [`files`](crate::files),
    /// [`FileHandle::from_path`], or [`FileHandle::from_bytes`] for what the app
    /// just made.
    pub fn file(mut self, file: FileHandle) -> Self {
        self.files.push(file);
        self
    }

    /// Adds several files.
    pub fn files(mut self, files: impl IntoIterator<Item = FileHandle>) -> Self {
        self.files.extend(files);
        self
    }

    /// Opens the share sheet. Call it in the click handler: browsers allow it
    /// only then.
    ///
    /// Answers when the sheet closes, or as soon as it is open where the system
    /// tells no more. Otherwise:
    ///
    /// - [`DeviceError::Unsupported`] when the system has no share sheet, a
    ///   browser does not take one of the files, or the link names a file or a
    ///   script, such as `file:` and `javascript:`.
    /// - [`DeviceError::NeedsUserGesture`] in a browser outside a click handler.
    /// - [`DeviceError::Platform`] when there is nothing to share, the link is
    ///   not a whole address, or a file cannot be read.
    pub fn send(self) -> DeviceFuture<Outcome> {
        match self.check() {
            Ok(content) => HOST.ask(|reply| ShareRequest::Send { content, reply }),
            Err(error) => DeviceFuture::ready(Err(error)),
        }
    }

    fn check(self) -> Result<Content, DeviceError> {
        let invalid = |message| Err(DeviceError::Platform { code: 0, message });
        let link = match self.link.as_deref().map(Url::parse).transpose() {
            Ok(link) if link.as_ref().is_none_or(is_link) => link,
            Ok(_) => return Err(DeviceError::Unsupported),
            Err(error) => {
                return invalid(format!(
                    "{:?} is not an address like \"https://example.com\": {error}",
                    self.link.unwrap_or_default()
                ));
            }
        };
        let text = self.text.filter(|text| !text.is_empty());
        if text.is_none() && link.is_none() && self.files.is_empty() {
            return invalid("there is nothing to share".to_owned());
        }
        Ok(Content {
            title: self.title.filter(|title| !title.is_empty()),
            text,
            link,
            files: self.files,
        })
    }
}

/// What the user did with the share sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Outcome {
    /// The user chose where it goes. No system tells whether it arrived.
    Shared,
    /// The user closed the sheet.
    Cancelled,
    /// The sheet opened, and the system tells no more. Android never does.
    Unknown,
}

/// What a [`Share`] holds, checked, for hosts: there is a text, a link or a
/// file.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Content {
    pub title: Option<String>,
    pub text: Option<String>,
    pub link: Option<Url>,
    pub files: Vec<FileHandle>,
}

impl Content {
    /// The text with the link after it, for systems that have one place for
    /// both.
    #[must_use]
    pub fn text_with_link(&self) -> Option<String> {
        match (&self.text, &self.link) {
            (Some(text), Some(link)) => Some(format!("{text}\n{link}")),
            (None, Some(link)) => Some(link.to_string()),
            (text, None) => text.clone(),
        }
    }

    /// Where each file is on the disk, for other apps to read. One that has no
    /// path, or would go away with its handle, is written to `folder`, which is
    /// for nothing else.
    ///
    /// The app that gets the files may read them long after the sheet closed. So
    /// they stay, and a later call removes them once they are a day old. Runs on
    /// a thread that may wait.
    ///
    /// # Errors
    ///
    /// When a file cannot be read or written.
    pub fn paths_in(&self, folder: &Path) -> Result<Vec<PathBuf>, DeviceError> {
        remove_old(folder);
        self.files
            .iter()
            .map(|file| match file.path() {
                Some(path) if !file.is_temporary() => {
                    std::path::absolute(path).map_err(|error| io_error(&error))
                }
                _ => write(file, folder),
            })
            .collect()
    }
}

fn remove_old(folder: &Path) {
    const KEPT: Duration = Duration::from_secs(24 * 60 * 60);

    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let age = entry
            .metadata()
            .and_then(|entry| entry.modified())
            .map(|time| time.elapsed().unwrap_or_default());
        if age.is_ok_and(|age| age > KEPT) {
            // Another app may still have it open. The next call tries again.
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// In a folder of its own, because two files may have the same name.
fn write(file: &FileHandle, folder: &Path) -> Result<PathBuf, DeviceError> {
    static NEXT: AtomicU64 = AtomicU64::new(0);

    let own = folder.join(format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    // An earlier process may have had the same number.
    let _ = fs::remove_dir_all(&own);
    fs::create_dir_all(&own).map_err(|error| io_error(&error))?;
    // A name may come from elsewhere, and must not lead out of the folder.
    let name = Path::new(file.name())
        .file_name()
        .unwrap_or("file".as_ref());
    let path = own.join(name);
    let mut target = fs::File::create(&path).map_err(|error| io_error(&error))?;
    file.copy_to(&mut target)?;
    Ok(path)
}

fn io_error(error: &io::Error) -> DeviceError {
    DeviceError::Platform {
        code: error.raw_os_error().unwrap_or(0).into(),
        message: error.to_string(),
    }
}

/// What an application asks of its host.
#[derive(Debug)]
pub enum ShareRequest {
    /// To answer before the handler returns.
    Capabilities { reply: DeviceReply<Capabilities> },
    Send {
        content: Content,
        reply: DeviceReply<Outcome>,
    },
}

static HOST: DeviceHost<ShareRequest> = DeviceHost::new();

/// Installs what opens the share sheet, for shells, in place of any earlier
/// one. `send` runs on the thread of each caller.
pub fn install_host(
    capabilities: Capabilities,
    send: impl Fn(Content, DeviceReply<Outcome>) + Send + Sync + 'static,
) {
    HOST.install(move |request| match request {
        ShareRequest::Capabilities { reply } => reply.send(Ok(capabilities)),
        ShareRequest::Send { content, reply } => send(content, reply),
    });
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests.
///
/// ```
/// use incular_platform::share::{self, Outcome, ShareRequest};
///
/// let _share = share::fake(|request| {
///     if let ShareRequest::Send { content, reply } = request {
///         println!("{:?}", content.text);
///         reply.send(Ok(Outcome::Shared));
///     }
/// });
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(ShareRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}
