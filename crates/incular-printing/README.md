# incular-printing

| Contract | Status |
| --- | --- |
| Ownership | Printing finished PDFs through the system's own print window, with fakes for tests. |
| Support | Android 8.0+, iOS, macOS, Windows and Linux with a desktop portal. The web without an outcome. |
| API class | application; reached as `incular::printing`. |

Prints a PDF with one call on Android, iOS, macOS, Windows, Linux and the web.
Apps reach it as `incular::printing` with the `printing` feature of `incular`.

```rust
use incular_platform::device::DeviceError;
use incular_printing::{self as printing, PrintJob, PrintOutcome};

async fn print_invoice(pdf: Vec<u8>) -> Result<(), DeviceError> {
    if printing::print(PrintJob::new("Invoice 7", pdf)).await? == PrintOutcome::Cancelled {
        println!("not printed");
    }
    Ok(())
}
```

The user picks the printer, the pages and the copies in the system's window. A
closed window is `Ok(PrintOutcome::Cancelled)`. Data that is no PDF is an error
before any window opens. No system asks for a permission.

| System | Prints through | Good to know |
| --- | --- | --- |
| Android | `PrintManager` | also saves as PDF |
| iOS | `UIPrintInteractionController` | one sheet at a time, then `Busy` |
| macOS | PDFKit and `NSPrintOperation` | a sheet on the app's window |
| Windows | `PrintDlgEx`, Windows' PDF reader and Direct2D | quitting the app at once can lose the job |
| Linux | the desktop portal | `Unavailable` without one; the window is not tied to the app's |
| Web | a hidden frame, or a new tab where the browser prints no frame | always `Unknown`; call it in a click handler |

Pages larger than the paper are made smaller. On Windows and macOS smaller ones
keep their size; elsewhere the system decides.

## Inside

- `system` is one file per platform, and a folder for Windows. It answers the
  requests that a `DeviceHost` of `incular-platform` passes on, or that a
  test's `fake` answers.
- `outcome` says what each system's codes mean, and `layout` puts a page on
  the paper for Windows. They compile on every host for the tests in
  `tests/unit`.
- `android/` is the Kotlin half, which `cargo incular` adds to the app.
