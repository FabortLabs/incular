//! The system clipboard, with the same calls on every platform.
//!
//! The functions need no context, may be called from any thread, and start at
//! once, so a call in a click handler still counts as the user's doing in a
//! browser. Native systems read and write beside the UI thread, however large
//! an image is, in the order of the calls. In a browser, wait for a write
//! before you read it back.
//!
//! Text fields copy and paste by themselves.

use crate::{
    CapabilitySupport, Clipboard, ClipboardError, ClipboardWriteReport, DataTransfer,
    MemoryClipboard, TransferFormat, TransferFormatCapabilities, TransferReadRequest,
    device::{
        DeviceError, DeviceEventHub, DeviceEventSender, DeviceEvents, DeviceFuture, DeviceHost,
        DeviceReply, FakeHost, post_to_ui_thread, spawn_blocking,
    },
};
use std::{
    collections::VecDeque,
    future::Future,
    pin::pin,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Waker},
};

/// What the clipboard of this system can do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Capabilities {
    pub read: TransferFormatCapabilities,
    pub write: TransferFormatCapabilities,
    /// Whether [`changes`] reports anything.
    pub changes: CapabilitySupport,
}

impl Capabilities {
    /// The same formats in both directions, and no reports of changes.
    #[must_use]
    pub const fn new(formats: TransferFormatCapabilities) -> Self {
        Self {
            read: formats,
            write: formats,
            changes: CapabilitySupport::Unsupported,
        }
    }
}

/// What the clipboard of this system can do. Never shows a prompt. Everything
/// is [`Unknown`](CapabilitySupport::Unknown) before the application runs.
#[must_use]
pub fn capabilities() -> Capabilities {
    let answer = HOST.ask(|reply| ClipboardRequest::Capabilities { reply });
    match pin!(answer).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Ok(capabilities)) => capabilities,
        _ => {
            let unknown = TransferFormatCapabilities::all(CapabilitySupport::Unknown);
            Capabilities {
                changes: CapabilitySupport::Unknown,
                ..Capabilities::new(unknown)
            }
        }
    }
}

/// Reads plain text, or `None` when the clipboard has none.
///
/// Call it when the user asks to paste: browsers and iOS may ask the user
/// first, and Android tells them.
pub fn read_text() -> DeviceFuture<Option<String>> {
    HOST.ask(|reply| ClipboardRequest::ReadText { reply })
}

/// Replaces the clipboard with plain text.
pub fn write_text(text: impl Into<String>) -> DeviceFuture<()> {
    let text = text.into();
    HOST.ask(|reply| ClipboardRequest::WriteText { text, reply })
}

/// Reads the requested formats. What the clipboard does not have is left out,
/// so the transfer can be empty. Ask only for what you use, because images
/// are decoded and files may be copied.
///
/// Answers [`DeviceError::Unsupported`] when this system can read none of the
/// formats, and otherwise like [`read_text`].
pub fn read(request: TransferReadRequest) -> DeviceFuture<DataTransfer> {
    HOST.ask(|reply| ClipboardRequest::Read { request, reply })
}

/// Replaces the clipboard. The report names the formats that this system had
/// to leave out; [`DeviceError::Unsupported`] says that nothing was left.
///
/// A transfer may hold one item, in several formats.
pub fn write(transfer: DataTransfer) -> DeviceFuture<ClipboardWriteReport> {
    HOST.ask(|reply| ClipboardRequest::Write { transfer, reply })
}

/// Reports that the clipboard changed, through this app or another, but not
/// what it holds. Several changes in a row may arrive as one.
///
/// Phones and macOS report what other apps did when this one becomes active
/// again. Where [`capabilities`] says that changes are unsupported, the stream
/// ends with [`DeviceError::Unsupported`].
pub fn changes() -> DeviceEvents<()> {
    let (sender, events) = DeviceEvents::channel(1);
    HOST.send(ClipboardRequest::Changes { sender });
    events
}

/// What an application asks of its host.
#[derive(Debug)]
pub enum ClipboardRequest {
    /// To answer before the handler returns.
    Capabilities {
        reply: DeviceReply<Capabilities>,
    },
    ReadText {
        reply: DeviceReply<Option<String>>,
    },
    WriteText {
        text: String,
        reply: DeviceReply<()>,
    },
    Read {
        request: TransferReadRequest,
        reply: DeviceReply<DataTransfer>,
    },
    Write {
        transfer: DataTransfer,
        reply: DeviceReply<ClipboardWriteReport>,
    },
    Changes {
        sender: DeviceEventSender<()>,
    },
}

impl ClipboardRequest {
    /// Answers with the contents of `clipboard`, which reports no changes.
    pub fn answer(self, clipboard: &mut dyn Clipboard) {
        match self {
            Self::Capabilities { reply } => {
                let formats = clipboard.capabilities();
                reply.send(Ok(Capabilities {
                    read: formats.read,
                    write: formats.write,
                    changes: CapabilitySupport::Unsupported,
                }));
            }
            // Nobody waits any more, and a read can bother the user.
            Self::ReadText { reply } if reply.is_abandoned() => {}
            Self::Read { reply, .. } if reply.is_abandoned() => {}
            Self::ReadText { reply } => {
                let request = TransferReadRequest::format(TransferFormat::PlainText);
                reply.send(read_from(clipboard, request).and_then(|transfer| {
                    let text = transfer.plain_text_value().map_err(ClipboardError::from)?;
                    Ok(text.map(|text| text.to_string()))
                }));
            }
            Self::WriteText { text, reply } => {
                let written = clipboard.write(DataTransfer::plain_text(text));
                reply.send(written.map(drop).map_err(DeviceError::from));
            }
            Self::Read { request, reply } => reply.send(read_from(clipboard, request)),
            Self::Write { transfer, reply } => {
                reply.send(clipboard.write(transfer).map_err(DeviceError::from));
            }
            Self::Changes { sender } => sender.fail(DeviceError::Unsupported),
        }
    }
}

fn read_from(
    clipboard: &mut dyn Clipboard,
    request: TransferReadRequest,
) -> Result<DataTransfer, DeviceError> {
    match clipboard.read(request) {
        Err(ClipboardError::Unavailable) => Ok(DataTransfer::default()),
        result => result.map_err(DeviceError::from),
    }
}

impl From<ClipboardError> for DeviceError {
    fn from(error: ClipboardError) -> Self {
        match error {
            ClipboardError::Unavailable => Self::Unavailable,
            ClipboardError::UnsupportedFormat(_) | ClipboardError::UnsupportedCombination => {
                Self::Unsupported
            }
            error => Self::Platform {
                code: 0,
                message: error.to_string(),
            },
        }
    }
}

static HOST: DeviceHost<ClipboardRequest> = DeviceHost::new();

/// Who listens to [`changes`] of the system's clipboard.
static CHANGES: DeviceEventHub<()> = DeviceEventHub::new();

/// Tells everyone who listens to [`changes`], for hosts, from any thread.
pub fn report_change() {
    CHANGES.send(&());
}

/// Has `sender` hear of every [`report_change`], for hosts.
pub fn add_listener(sender: DeviceEventSender<()>) {
    CHANGES.add(sender);
}

/// Installs what answers clipboard requests, in place of any earlier one.
/// `handler` runs on the thread of each caller.
pub fn install_host(handler: impl Fn(ClipboardRequest) + Send + Sync + 'static) {
    HOST.install(handler);
}

/// A system clipboard that any thread may use, if it can wait.
#[derive(Clone, Copy, Debug)]
pub struct BlockingClipboard {
    pub capabilities: Capabilities,
    /// Opens the clipboard, on the thread that then uses and drops it.
    pub open: fn() -> Box<dyn Clipboard>,
    /// Starts to call [`report_change`] for as long as the application runs. Runs
    /// on the UI thread, once somebody listens. `None` where the system does
    /// not report them.
    pub watch: Option<fn() -> Result<(), DeviceError>>,
}

/// Installs a host that uses `clipboard` in the background, for native shells.
pub fn install_blocking_host(clipboard: BlockingClipboard) {
    let BlockingClipboard {
        mut capabilities,
        open,
        watch,
    } = clipboard;
    capabilities.changes = if watch.is_some() {
        CapabilitySupport::Supported
    } else {
        CapabilitySupport::Unsupported
    };
    let queue = Arc::new(Queue::default());
    install_host(move |request| match request {
        ClipboardRequest::Capabilities { reply } => reply.send(Ok(capabilities)),
        ClipboardRequest::Changes { sender } => match watch {
            Some(watch) => post_to_ui_thread(move || listen(sender, watch)),
            None => sender.fail(DeviceError::Unsupported),
        },
        request => queue.add(request, open),
    });
}

fn listen(sender: DeviceEventSender<()>, watch: fn() -> Result<(), DeviceError>) {
    static WATCHES: AtomicBool = AtomicBool::new(false);
    if !WATCHES.load(Ordering::Acquire) {
        if let Err(error) = watch() {
            return sender.fail(error);
        }
        WATCHES.store(true, Ordering::Release);
    }
    add_listener(sender);
}

/// Requests in the order of the calls, for one background thread at a time.
#[derive(Default)]
struct Queue(Mutex<Waiting>);

#[derive(Default)]
struct Waiting {
    requests: VecDeque<ClipboardRequest>,
    /// A background thread works through `requests`.
    running: bool,
}

impl Queue {
    fn add(self: &Arc<Self>, request: ClipboardRequest, open: fn() -> Box<dyn Clipboard>) {
        {
            let mut waiting = self.lock();
            waiting.requests.push_back(request);
            if std::mem::replace(&mut waiting.running, true) {
                return;
            }
        }
        let worker = Worker {
            queue: self.clone(),
            finished: false,
        };
        drop(spawn_blocking(move || {
            // Not kept for later: on X11 the last one to close hands the
            // contents to the clipboard manager, so that they outlive the app.
            let mut clipboard = open();
            while let Some(request) = worker.queue.next() {
                request.answer(clipboard.as_mut());
            }
            worker.finish();
            Ok(())
        }));
    }

    fn next(&self) -> Option<ClipboardRequest> {
        let mut waiting = self.lock();
        let request = waiting.requests.pop_front();
        waiting.running = request.is_some();
        request
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Answers what is left when the background thread never ran or panicked.
struct Worker {
    queue: Arc<Queue>,
    finished: bool,
}

impl Worker {
    fn finish(mut self) {
        self.finished = true;
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let left = {
            let mut waiting = self.queue.lock();
            waiting.running = false;
            std::mem::take(&mut waiting.requests)
        };
        // Each says that the application stopped.
        drop(left);
    }
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests that need an error or a slow answer. [`fake_memory`] is enough
/// for the others. See [`DeviceHost::fake`] for tests that run at the same
/// time.
pub fn fake(handler: impl Fn(ClipboardRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}

/// Puts an empty clipboard in memory in place of the system's until the result
/// is dropped, for tests. It supports every format, and [`changes`].
///
/// ```
/// use incular_platform::clipboard;
///
/// # async fn test() -> Result<(), incular_platform::device::DeviceError> {
/// let _clipboard = clipboard::fake_memory();
/// clipboard::write_text("hello").await?;
/// assert_eq!(clipboard::read_text().await?.as_deref(), Some("hello"));
/// # Ok(())
/// # }
/// ```
pub fn fake_memory() -> FakeHost {
    let memory = Mutex::new(MemoryClipboard::default());
    let listeners = DeviceEventHub::new();
    fake(move |request| {
        let writes = match request {
            ClipboardRequest::Changes { sender } => return listeners.add(sender),
            ClipboardRequest::Capabilities { reply } => {
                let all = TransferFormatCapabilities::all(CapabilitySupport::Supported);
                return reply.send(Ok(Capabilities {
                    changes: CapabilitySupport::Supported,
                    ..Capabilities::new(all)
                }));
            }
            ClipboardRequest::WriteText { .. } | ClipboardRequest::Write { .. } => true,
            ClipboardRequest::ReadText { .. } | ClipboardRequest::Read { .. } => false,
        };
        request.answer(&mut *memory.lock().unwrap_or_else(PoisonError::into_inner));
        if writes {
            listeners.send(&());
        }
    })
}
