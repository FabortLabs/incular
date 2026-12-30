//! The system clipboard (`UIPasteboard`), which any thread may use.
//!
//! iOS asks the user before an app reads what another one copied, unless a
//! paste button of the system started it. The read waits for the answer, and
//! finds nothing after a refusal. Looking at the types never asks.

use block2::RcBlock;
use image::{ExtendedColorType, ImageEncoder as _, ImageFormat, codecs::png::PngEncoder};
use incular_platform::{
    CapabilitySupport, Clipboard, ClipboardCapabilities, ClipboardError, ClipboardWriteReport,
    DataTransfer, TransferFormat, TransferFormatCapabilities, TransferImage, TransferItem,
    TransferReadRequest, TransferRepresentation,
    clipboard::{BlockingClipboard, Capabilities, install_blocking_host, report_change},
    device::DeviceError,
};
use objc2::{
    AnyThread as _,
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_core_foundation::{CGPoint, CGSize};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSError, NSItemProvider, NSNotification, NSNotificationCenter,
    NSString, NSURL,
};
use objc2_ui_kit::{
    UIApplicationDidBecomeActiveNotification, UIGraphicsImageRenderer,
    UIGraphicsImageRendererContext, UIGraphicsImageRendererFormat, UIImage, UIImageOrientation,
    UIPasteboard, UIPasteboardChangedNotification,
};
use std::{
    cell::Cell,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    ptr::NonNull,
    sync::{
        Once,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};

const TEXT: &str = "public.utf8-plain-text";
const HTML: &str = "public.html";
const PNG: &str = "public.png";

const FORMATS: TransferFormatCapabilities = TransferFormatCapabilities {
    plain_text: CapabilitySupport::Supported,
    html: CapabilitySupport::Supported,
    files: CapabilitySupport::Supported,
    rgba8_image: CapabilitySupport::Supported,
    ..TransferFormatCapabilities::all(CapabilitySupport::Unsupported)
};

pub(super) struct IosClipboard;

/// Lets `incular_platform::clipboard` use the pasteboard in the background.
pub(super) fn install() {
    install_blocking_host(BlockingClipboard {
        capabilities: Capabilities::new(FORMATS),
        open: || Box::new(IosClipboard),
        watch: Some(watch),
    });
}

/// UIKit's notification is about this app's own changes; the counter also
/// tells what others did before the user came back. Runs on the main thread,
/// and the observers stay until the process ends.
fn watch() -> Result<(), DeviceError> {
    // SAFETY: a plain property read.
    let changes = || unsafe { UIPasteboard::generalPasteboard().changeCount() };
    let last = Cell::new(changes());
    let changed = RcBlock::new(move |_: NonNull<NSNotification>| {
        let now = changes();
        if last.replace(now) != now {
            report_change();
        }
    });
    let main_queue = objc2_foundation::NSOperationQueue::mainQueue();
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: the names are constants of UIKit. The block runs on the main
    // queue only, where it was made, and the center copies it.
    unsafe {
        for name in [
            UIPasteboardChangedNotification,
            UIApplicationDidBecomeActiveNotification,
        ] {
            center.addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                Some(&main_queue),
                &changed,
            );
        }
    }
    Ok(())
}

impl Clipboard for IosClipboard {
    fn capabilities(&self) -> ClipboardCapabilities {
        ClipboardCapabilities {
            read: FORMATS,
            write: FORMATS,
            lazy_write: CapabilitySupport::Unsupported,
        }
    }

    fn read(&mut self, request: TransferReadRequest) -> Result<DataTransfer, ClipboardError> {
        if let [first, ..] = request.requested_formats()
            && !request
                .requested_formats()
                .iter()
                .any(|format| FORMATS.support(format) == CapabilitySupport::Supported)
        {
            return Err(ClipboardError::UnsupportedFormat(first.clone()));
        }
        // Background threads have no pool of their own.
        autoreleasepool(|_| {
            let pasteboard = UIPasteboard::generalPasteboard();
            let mut found = Vec::new();
            // One format that cannot be read does not take the others along.
            let mut first_error = None;
            if request.includes(&TransferFormat::PlainText) {
                // SAFETY: a plain property read.
                let text = unsafe { pasteboard.string() };
                found.extend(text.map(|text| TransferRepresentation::plain_text(text.to_string())));
            }
            if request.includes(&TransferFormat::Html) {
                let html = pasteboard.dataForPasteboardType(&NSString::from_str(HTML));
                found.extend(html.map(|html| {
                    TransferRepresentation::html(String::from_utf8_lossy(&html.to_vec()))
                }));
            }
            if request.includes(&TransferFormat::Rgba8Image) {
                match read_image(&pasteboard) {
                    Ok(image) => found.extend(image.map(TransferRepresentation::rgba8_image)),
                    Err(error) => first_error = Some(error),
                }
            }
            if request.includes(&TransferFormat::Files) {
                match read_files(&pasteboard) {
                    Ok(files) if files.is_empty() => {}
                    Ok(files) => found.push(TransferRepresentation::files(files)),
                    Err(error) => {
                        first_error.get_or_insert(error);
                    }
                }
            }
            if found.is_empty() {
                return Err(first_error.unwrap_or(ClipboardError::Unavailable));
            }
            Ok(DataTransfer::single(TransferItem::new(found)?))
        })
    }

    fn write(&mut self, transfer: DataTransfer) -> Result<ClipboardWriteReport, ClipboardError> {
        if transfer.items().len() != 1 {
            return Err(ClipboardError::UnsupportedCombination);
        }
        let written = autoreleasepool(|_| match transfer.files_value()? {
            Some(files) => {
                write_files(&files)?;
                Ok(vec![TransferFormat::Files])
            }
            None => write_data(&transfer),
        })?;
        let (written, skipped) = transfer
            .formats()
            .into_iter()
            .partition(|format| written.contains(format));
        Ok(ClipboardWriteReport { written, skipped })
    }

    /// Reading may ask the user; this does not.
    fn has_text(&mut self) -> bool {
        // SAFETY: a plain question.
        unsafe { UIPasteboard::generalPasteboard().hasStrings() }
    }
}

fn failed(error: impl std::fmt::Display) -> ClipboardError {
    ClipboardError::Backend(error.to_string())
}

fn read_image(pasteboard: &UIPasteboard) -> Result<Option<TransferImage>, ClipboardError> {
    let png = pasteboard
        .dataForPasteboardType(&NSString::from_str(PNG))
        // Photos are JPEG or HEIC, which UIKit decodes.
        // SAFETY: a plain property read.
        .or_else(|| upright(unsafe { pasteboard.image() }?).png_representation());
    let Some(png) = png else {
        return Ok(None);
    };
    let image = image::load_from_memory_with_format(&png.to_vec(), ImageFormat::Png)
        .map_err(failed)?
        .into_rgba8();
    let (width, height) = image.dimensions();
    Ok(Some(TransferImage::new(width, height, image.into_raw())?))
}

/// Cameras store how to turn a photo beside it, where a PNG has no place.
fn upright(image: Retained<UIImage>) -> Retained<UIImage> {
    // SAFETY: plain properties of an image that no other thread has.
    let (orientation, size, scale) =
        unsafe { (image.imageOrientation(), image.size(), image.scale()) };
    if orientation == UIImageOrientation::Up {
        return image;
    }
    let format = UIGraphicsImageRendererFormat::preferredFormat();
    format.setScale(1.0);
    let renderer = UIGraphicsImageRenderer::initWithSize_format(
        UIGraphicsImageRenderer::alloc(),
        CGSize::new(size.width * scale, size.height * scale),
        &format,
    );
    let draw = RcBlock::new(move |_: NonNull<UIGraphicsImageRendererContext>| {
        image.drawInRect(objc2_core_foundation::CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(size.width * scale, size.height * scale),
        ));
    });
    // SAFETY: the renderer runs the block during the call.
    unsafe { renderer.imageWithActions(RcBlock::as_ptr(&draw)) }
}

/// Files of other apps can only be read while they are handed over, so they
/// are copied.
fn read_files(pasteboard: &UIPasteboard) -> Result<Vec<PathBuf>, ClipboardError> {
    // SAFETY: a plain property read.
    let providers = unsafe { pasteboard.itemProviders() };
    let mut files = Vec::new();
    for provider in &providers {
        // Copied text and links come as files too, but without a name.
        let is_text = ["public.text", "public.url"]
            .iter()
            .any(|kind| provider.hasItemConformingToTypeIdentifier(&NSString::from_str(kind)));
        if is_text && provider.suggestedName().is_none() {
            continue;
        }
        let Some(kind) = provider.registeredTypeIdentifiers().firstObject() else {
            continue;
        };
        let (sender, copied) = mpsc::channel();
        let loaded = RcBlock::new(move |file: *mut NSURL, _: *mut NSError| {
            // SAFETY: null, or alive during the call.
            let path = unsafe { file.as_ref() }.and_then(|file| file.path());
            let copy = path.map(|path| keep(Path::new(&path.to_string())));
            // The receiver waits below.
            let _ = sender.send(copy);
        });
        // SAFETY: the block owns what it uses, and may be sent between threads.
        unsafe {
            provider.loadFileRepresentationForTypeIdentifier_completionHandler(&kind, &loaded);
        }
        // UIKit answers on a thread of its own.
        drop(loaded);
        if let Ok(Some(copy)) = copied.recv() {
            files.push(copy.map_err(failed)?);
        }
    }
    Ok(files)
}

/// Moves `file` into a directory of its own, so that it keeps its name.
fn keep(file: &Path) -> io::Result<PathBuf> {
    static EMPTIED: Once = Once::new();
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let kept = std::env::temp_dir().join("incular-clipboard");
    // What an earlier run of the app left.
    EMPTIED.call_once(|| drop(fs::remove_dir_all(&kept)));
    let directory = kept.join(NEXT.fetch_add(1, Ordering::Relaxed).to_string());
    fs::create_dir_all(&directory)?;
    let copy = directory.join(file.file_name().unwrap_or(OsStr::new("file")));
    if fs::rename(file, &copy).is_err() {
        fs::copy(file, &copy)?;
    }
    Ok(copy)
}

fn write_files(files: &[PathBuf]) -> Result<(), ClipboardError> {
    let providers = files
        .iter()
        .map(|file| {
            if !file.is_file() {
                return Err(failed(format_args!("{} is not a file", file.display())));
            }
            let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
            // SAFETY: there is a URL.
            unsafe { NSItemProvider::initWithContentsOfURL(NSItemProvider::alloc(), Some(&url)) }
                .ok_or_else(|| failed(format_args!("iOS cannot share {}", file.display())))
        })
        .collect::<Result<Vec<_>, _>>()?;
    // SAFETY: a plain property write.
    unsafe {
        UIPasteboard::generalPasteboard()
            .setItemProviders(&NSArray::from_retained_slice(&providers));
    }
    Ok(())
}

/// Everything but files goes into one item. Returns what did.
fn write_data(transfer: &DataTransfer) -> Result<Vec<TransferFormat>, ClipboardError> {
    let mut written = Vec::new();
    let mut kinds = Vec::new();
    let mut values: Vec<Retained<AnyObject>> = Vec::new();
    let mut add = |format, kind, value| {
        written.push(format);
        kinds.push(NSString::from_str(kind));
        values.push(value);
    };
    if let Some(text) = transfer.plain_text_value()? {
        let text = NSString::from_str(&text);
        add(TransferFormat::PlainText, TEXT, text.into());
    }
    if let Some(html) = transfer.html_value()? {
        let html = NSData::with_bytes(html.as_bytes());
        add(TransferFormat::Html, HTML, html.into());
    }
    if let Some(image) = transfer.image_value()? {
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(
                image.rgba(),
                image.width(),
                image.height(),
                ExtendedColorType::Rgba8,
            )
            .map_err(failed)?;
        let png = NSData::from_vec(png);
        add(TransferFormat::Rgba8Image, PNG, png.into());
    }
    if written.is_empty() {
        return Err(transfer.formats().into_iter().next().map_or(
            ClipboardError::UnsupportedCombination,
            ClipboardError::UnsupportedFormat,
        ));
    }
    let kinds: Vec<&NSString> = kinds.iter().map(|kind| &**kind).collect();
    let item = NSDictionary::from_retained_objects(&kinds, &values);
    // SAFETY: the values are strings and data, as the types ask.
    unsafe {
        UIPasteboard::generalPasteboard().setItems(&NSArray::from_retained_slice(&[item]));
    }
    Ok(written)
}
