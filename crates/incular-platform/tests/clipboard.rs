//! Clipboard requests reach the host in order, and its answers the caller.

use futures_core::Stream as _;
use incular_platform::{
    CapabilitySupport, Clipboard, ClipboardCapabilities, ClipboardError, ClipboardWriteReport,
    DataTransfer, MediaType, MemoryClipboard, TransferFormat, TransferFormatCapabilities,
    TransferImage, TransferReadRequest, TransferRepresentation,
    clipboard::{
        self, BlockingClipboard, Capabilities, ClipboardRequest, install_blocking_host,
        report_change,
    },
    device::{
        BackgroundWork, DeviceError, DeviceEvents, DeviceFuture, install_background,
        install_ui_thread,
    },
};
use std::{
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::{Pin, pin},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll, Waker},
};

fn answer<T>(future: &mut DeviceFuture<T>) -> Poll<Result<T, DeviceError>> {
    pin!(future).poll(&mut Context::from_waker(Waker::noop()))
}

fn next(events: &mut DeviceEvents<()>) -> Poll<Option<Result<(), DeviceError>>> {
    Pin::new(events).poll_next(&mut Context::from_waker(Waker::noop()))
}

#[track_caller]
fn ready<T: std::fmt::Debug>(mut future: DeviceFuture<T>) -> Result<T, DeviceError> {
    match answer(&mut future) {
        Poll::Ready(result) => result,
        Poll::Pending => panic!("the host has not answered"),
    }
}

#[test]
fn a_memory_fake_holds_every_format_and_reports_changes() {
    let _clipboard = clipboard::fake_memory();
    let capabilities = clipboard::capabilities();
    assert_eq!(capabilities.read.html, CapabilitySupport::Supported);
    assert_eq!(capabilities.changes, CapabilitySupport::Supported);
    assert_eq!(ready(clipboard::read_text()), Ok(None));

    let mut changes = clipboard::changes();
    assert_eq!(next(&mut changes), Poll::Pending);
    ready(clipboard::write_text("one")).unwrap();
    ready(clipboard::write_text("two")).unwrap();
    // Two changes in a row arrive as one.
    assert_eq!(next(&mut changes), Poll::Ready(Some(Ok(()))));
    assert_eq!(next(&mut changes), Poll::Pending);
    assert_eq!(ready(clipboard::read_text()), Ok(Some("two".into())));

    let rich = DataTransfer::html("<b>x</b>", "x");
    let report = ready(clipboard::write(rich)).unwrap();
    assert!(report.skipped.is_empty());
    let html = TransferReadRequest::format(TransferFormat::Html);
    let read = ready(clipboard::read(html)).unwrap();
    assert_eq!(read.html_value().unwrap().as_deref(), Some("<b>x</b>"));
    assert_eq!(read.plain_text_value(), Ok(None));

    let image = TransferImage::new(1, 1, [1, 2, 3, 4]).unwrap();
    ready(clipboard::write(DataTransfer::image(image.clone()))).unwrap();
    let read = ready(clipboard::read(TransferReadRequest::all())).unwrap();
    assert_eq!(read.image_value(), Ok(Some(image)));
    assert_eq!(ready(clipboard::read_text()), Ok(None));

    ready(clipboard::write(DataTransfer::files(["/a", "/b"]))).unwrap();
    let read = ready(clipboard::read(TransferReadRequest::all())).unwrap();
    assert_eq!(read.files_value().unwrap().unwrap().len(), 2);
}

#[test]
fn a_fake_can_refuse() {
    let _clipboard = clipboard::fake(|request| match request {
        ClipboardRequest::ReadText { reply } => reply.send(Err(DeviceError::NeedsUserGesture)),
        request => request.answer(&mut MemoryClipboard::default()),
    });
    assert_eq!(
        ready(clipboard::read_text()),
        Err(DeviceError::NeedsUserGesture)
    );
    assert_eq!(
        next(&mut clipboard::changes()),
        Poll::Ready(Some(Err(DeviceError::Unsupported)))
    );
}

static BACKGROUND: Mutex<Vec<BackgroundWork>> = Mutex::new(Vec::new());
static CONTENTS: Mutex<Option<DataTransfer>> = Mutex::new(None);
static READS: AtomicUsize = AtomicUsize::new(0);
static WATCHES: AtomicUsize = AtomicUsize::new(0);

/// Runs what waits, and returns how many threads it would have taken.
fn run_background() -> usize {
    let work = std::mem::take(&mut *BACKGROUND.lock().unwrap());
    let count = work.len();
    for work in work {
        match work {
            BackgroundWork::Blocking(work) => {
                let _ = catch_unwind(AssertUnwindSafe(work));
            }
            BackgroundWork::Future(_) | BackgroundWork::Sleep(..) => {
                panic!("the clipboard may wait")
            }
        }
    }
    count
}

/// A system that only knows text.
struct TextClipboard;

impl Clipboard for TextClipboard {
    fn capabilities(&self) -> ClipboardCapabilities {
        ClipboardCapabilities::default()
    }

    fn read(&mut self, request: TransferReadRequest) -> Result<DataTransfer, ClipboardError> {
        READS.fetch_add(1, Ordering::Relaxed);
        if !request.includes(&TransferFormat::PlainText) {
            let format = request.requested_formats()[0].clone();
            return Err(ClipboardError::UnsupportedFormat(format));
        }
        let contents = CONTENTS.lock().unwrap().clone();
        contents.ok_or(ClipboardError::Unavailable)
    }

    fn write(&mut self, transfer: DataTransfer) -> Result<ClipboardWriteReport, ClipboardError> {
        let text = transfer.plain_text_value()?;
        assert_ne!(text.as_deref(), Some("panic"), "asked to");
        *CONTENTS.lock().unwrap() = Some(transfer);
        Ok(ClipboardWriteReport::all_written(vec![
            TransferFormat::PlainText,
        ]))
    }
}

/// One test, because the host belongs to the whole process.
#[test]
fn a_blocking_host_answers_in_order_beside_the_ui_thread() {
    install_ui_thread(|work| work());
    install_background(|work| BACKGROUND.lock().unwrap().push(work));
    let text = TransferFormatCapabilities {
        plain_text: CapabilitySupport::Supported,
        ..TransferFormatCapabilities::all(CapabilitySupport::Unsupported)
    };
    install_blocking_host(BlockingClipboard {
        capabilities: Capabilities::new(text),
        open: || Box::new(TextClipboard),
        watch: Some(|| {
            WATCHES.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }),
    });
    let capabilities = clipboard::capabilities();
    assert_eq!(capabilities.read, text);
    assert_eq!(capabilities.changes, CapabilitySupport::Supported);

    // One thread for all that waits, in the order of the calls.
    let mut before = clipboard::read_text();
    let mut written = clipboard::write_text("one");
    let mut after = clipboard::read_text();
    drop(clipboard::read_text());
    assert_eq!(answer(&mut before), Poll::Pending);
    assert_eq!(run_background(), 1);
    assert_eq!(answer(&mut before), Poll::Ready(Ok(None)));
    assert_eq!(answer(&mut written), Poll::Ready(Ok(())));
    assert_eq!(answer(&mut after), Poll::Ready(Ok(Some("one".into()))));
    assert_eq!(
        READS.load(Ordering::Relaxed),
        2,
        "a read nobody waits for is skipped"
    );

    let mut html = clipboard::read(TransferReadRequest::format(TransferFormat::Html));
    assert_eq!(run_background(), 1, "a later request starts a new thread");
    assert_eq!(
        answer(&mut html),
        Poll::Ready(Err(DeviceError::Unsupported))
    );

    // A panic must not leave later requests waiting.
    let mut panics = clipboard::write_text("panic");
    let mut left = clipboard::read_text();
    assert_eq!(run_background(), 1);
    assert_eq!(answer(&mut panics), Poll::Ready(Err(DeviceError::Stopped)));
    assert_eq!(answer(&mut left), Poll::Ready(Err(DeviceError::Stopped)));
    let mut again = clipboard::read_text();
    assert_eq!(run_background(), 1);
    assert_eq!(answer(&mut again), Poll::Ready(Ok(Some("one".into()))));

    // Nothing watches until somebody listens, and then one does for all.
    assert_eq!(WATCHES.load(Ordering::Relaxed), 0);
    let mut first = clipboard::changes();
    let mut second = clipboard::changes();
    assert_eq!(WATCHES.load(Ordering::Relaxed), 1);
    report_change();
    assert_eq!(next(&mut first), Poll::Ready(Some(Ok(()))));
    assert_eq!(next(&mut second), Poll::Ready(Some(Ok(()))));
}

#[test]
fn a_transfer_gives_values_by_type() {
    let custom = MediaType::new("application/x-test").unwrap();
    let transfer = DataTransfer::single(
        incular_platform::TransferItem::new([
            TransferRepresentation::plain_text("t"),
            TransferRepresentation::custom(custom, [1_u8]),
        ])
        .unwrap(),
    );
    assert_eq!(transfer.plain_text_value().unwrap().as_deref(), Some("t"));
    assert_eq!(transfer.html_value(), Ok(None));
    assert_eq!(transfer.image_value(), Ok(None));
    assert_eq!(transfer.files_value(), Ok(None));
}
