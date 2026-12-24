//! The system clipboard (`UIPasteboard`), plain text only, as Flutter's
//! `Clipboard` on iOS.

use incular_platform::{
    CapabilitySupport, Clipboard, ClipboardCapabilities, ClipboardError, ClipboardWriteReport,
    DataTransfer, TransferData, TransferFormat, TransferFormatCapabilities, TransferReadRequest,
};
use objc2_foundation::NSString;
use objc2_ui_kit::UIPasteboard;

pub(super) struct IosClipboard;

impl Clipboard for IosClipboard {
    fn capabilities(&self) -> ClipboardCapabilities {
        let formats = TransferFormatCapabilities {
            plain_text: CapabilitySupport::Supported,
            ..TransferFormatCapabilities::all(CapabilitySupport::Unsupported)
        };
        ClipboardCapabilities {
            read: formats,
            write: formats,
            lazy_write: CapabilitySupport::Unsupported,
        }
    }

    fn read(&mut self, request: TransferReadRequest) -> Result<DataTransfer, ClipboardError> {
        // SAFETY: a plain property read on the main thread.
        let text = unsafe { UIPasteboard::generalPasteboard().string() }
            .ok_or(ClipboardError::Unavailable)?;
        let filtered = DataTransfer::plain_text(text.to_string()).filtered(&request);
        if filtered.is_empty() {
            Err(ClipboardError::Unavailable)
        } else {
            Ok(filtered)
        }
    }

    fn write(&mut self, transfer: DataTransfer) -> Result<ClipboardWriteReport, ClipboardError> {
        let Some(TransferData::Text(text)) = transfer.materialize(&TransferFormat::PlainText)?
        else {
            return Err(transfer.formats().into_iter().next().map_or(
                ClipboardError::Unavailable,
                ClipboardError::UnsupportedFormat,
            ));
        };
        // SAFETY: a plain property write on the main thread.
        unsafe { UIPasteboard::generalPasteboard().setString(Some(&NSString::from_str(&text))) };
        let mut report = ClipboardWriteReport::all_written(vec![TransferFormat::PlainText]);
        report.skipped = transfer
            .formats()
            .into_iter()
            .filter(|format| *format != TransferFormat::PlainText)
            .collect();
        Ok(report)
    }

    /// Reading would show the user a paste notice; asking does not.
    fn has_text(&mut self) -> bool {
        // SAFETY: a plain question on the main thread.
        unsafe { UIPasteboard::generalPasteboard().hasStrings() }
    }
}
