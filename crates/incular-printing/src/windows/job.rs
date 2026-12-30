//! A print job, from the user's choice to the printer's queue.

use super::{
    dialog::{Choice, Settings},
    draw::Printer,
    platform_error,
};
use crate::{
    PrintOutcome,
    layout::chosen_pages,
    outcome::{is_windows_cancel, platform},
};
use incular_platform::device::DeviceError;
use std::{
    sync::mpsc::{self, RecvTimeoutError},
    time::Duration,
};
use windows::{
    Data::Pdf::PdfDocument,
    Win32::{
        Foundation::E_NOTIMPL,
        Graphics::{
            Direct2D::{
                Common::D2D_SIZE_F, D2D1_COLOR_SPACE_SRGB, D2D1_PRINT_CONTROL_PROPERTIES,
                D2D1_PRINT_FONT_SUBSET_MODE_DEFAULT,
            },
            Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
            Printing::PrintTicket::{
                PTCloseProvider, PTConvertDevModeToPrintTicket, PTOpenProvider, kPTJobScope,
            },
        },
        Storage::Xps::Printing::{
            IPrintDocumentPackageStatusEvent, IPrintDocumentPackageStatusEvent_Impl,
            IPrintDocumentPackageTarget, IPrintDocumentPackageTargetFactory,
            PrintDocumentPackageCompletion_Canceled, PrintDocumentPackageCompletion_Completed,
            PrintDocumentPackageCompletion_Failed, PrintDocumentPackageStatus,
            PrintDocumentPackageTargetFactory,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO,
            IConnectionPoint, IConnectionPointContainer, IDispatch_Impl, IStream, ITypeInfo,
            STREAM_SEEK_SET, StructuredStorage::CreateStreamOnHGlobal,
        },
        System::Variant::VARIANT,
    },
    core::{GUID, HSTRING, Interface as _, PCWSTR, Result, implement},
};

/// For the few effects that a printer cannot draw as shapes, such as soft
/// shadows. The default, 150, shows on paper.
const PICTURE_DPI: f32 = 300.0;

/// How long the queue may say nothing. "Microsoft Print to PDF" asks for a file
/// meanwhile, and the user may think about it.
const PATIENCE: Duration = Duration::from_secs(5 * 60);

/// Sends the chosen pages and waits until the queue has them all.
pub(super) fn send(
    document: &PdfDocument,
    name: &HSTRING,
    choice: &Choice,
) -> std::result::Result<PrintOutcome, DeviceError> {
    let target = target(name, choice).map_err(platform_error)?;
    let progress = Progress::watch(&target).map_err(platform_error)?;
    if let Err(error) = print(document, choice, &target) {
        // Pages fail once the user has cancelled the job.
        if is_windows_cancel(error.code().0) || progress.is_cancelled() {
            return Ok(PrintOutcome::Cancelled);
        }
        // SAFETY: a plain call. The first error is the one to report.
        let _ = unsafe { target.Cancel() };
        return Err(platform_error(error));
    }
    progress.finish()
}

fn target(name: &HSTRING, choice: &Choice) -> Result<IPrintDocumentPackageTarget> {
    let ticket = ticket(&choice.printer, &choice.settings)?;
    // SAFETY: plain calls with live arguments. Without a stream for the output
    // it goes to the printer.
    unsafe {
        let factory: IPrintDocumentPackageTargetFactory = CoCreateInstance(
            &PrintDocumentPackageTargetFactory,
            None,
            CLSCTX_INPROC_SERVER,
        )?;
        factory.CreateDocumentPackageTargetForPrintJob(&choice.printer, name, None, &ticket)
    }
}

/// The settings in the form that this way to print wants: XML, which the
/// printer's driver writes.
fn ticket(printer: &HSTRING, settings: &Settings) -> Result<IStream> {
    // SAFETY: `settings` holds as many bytes as it says, in the layout of the
    // printer that `printer` names, and lives through the calls. They use its
    // wide form, whatever the type says. The provider is closed after use.
    unsafe {
        let ticket = CreateStreamOnHGlobal(Default::default(), true)?;
        let provider = PTOpenProvider(printer, 1)?;
        let converted = PTConvertDevModeToPrintTicket(
            provider,
            settings.len() as u32,
            settings.as_ptr().cast(),
            kPTJobScope,
            &ticket,
        );
        // Nothing depends on it any more.
        let _ = PTCloseProvider(provider);
        converted?;
        ticket.Seek(0, STREAM_SEEK_SET, None)?;
        Ok(ticket)
    }
}

fn print(
    document: &PdfDocument,
    choice: &Choice,
    target: &IPrintDocumentPackageTarget,
) -> Result<()> {
    let printer = Printer::new()?;
    let properties = D2D1_PRINT_CONTROL_PROPERTIES {
        fontSubset: D2D1_PRINT_FONT_SUBSET_MODE_DEFAULT,
        rasterDPI: PICTURE_DPI,
        colorSpace: D2D1_COLOR_SPACE_SRGB,
    };
    let paper = D2D_SIZE_F {
        width: choice.paper.width,
        height: choice.paper.height,
    };
    // SAFETY: plain calls with live arguments.
    let control = unsafe {
        let pictures: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        printer
            .device
            .CreatePrintControl(&pictures, target, Some(&raw const properties))?
    };
    for page in chosen_pages(&choice.ranges, document.PageCount()?) {
        let page = document.GetPage(page)?;
        // SAFETY: plain calls. The list is closed after it was drawn to, as
        // the printer wants it.
        unsafe {
            let commands = printer.context.CreateCommandList()?;
            printer.draw(&page, choice.paper, &commands.cast()?)?;
            commands.Close()?;
            control.AddPage(&commands, paper, None, None, None)?;
        }
        page.Close()?;
    }
    // SAFETY: a plain call. It sends the rest.
    unsafe { control.Close() }
}

/// What Windows says about a job on its way.
struct Progress {
    statuses: mpsc::Receiver<PrintDocumentPackageStatus>,
    source: IConnectionPoint,
    cookie: u32,
}

impl Progress {
    fn watch(target: &IPrintDocumentPackageTarget) -> Result<Self> {
        let (sender, statuses) = mpsc::channel();
        let listener: IPrintDocumentPackageStatusEvent = Listener(sender).into();
        let sources: IConnectionPointContainer = target.cast()?;
        // SAFETY: plain calls. The listener may be called on any thread.
        unsafe {
            let source = sources.FindConnectionPoint(&IPrintDocumentPackageStatusEvent::IID)?;
            let cookie = source.Advise(&listener)?;
            Ok(Self {
                statuses,
                source,
                cookie,
            })
        }
    }

    /// Whether the statuses so far say so. For a job that has failed.
    fn is_cancelled(&self) -> bool {
        self.statuses
            .try_iter()
            .any(|status| status.Completion == PrintDocumentPackageCompletion_Canceled)
    }

    fn finish(&self) -> std::result::Result<PrintOutcome, DeviceError> {
        loop {
            let status = match self.statuses.recv_timeout(PATIENCE) {
                Ok(status) => status,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    return Ok(PrintOutcome::Unknown);
                }
            };
            #[allow(non_upper_case_globals, reason = "the names of Windows")]
            match status.Completion {
                PrintDocumentPackageCompletion_Completed => return Ok(PrintOutcome::Sent),
                PrintDocumentPackageCompletion_Canceled => return Ok(PrintOutcome::Cancelled),
                PrintDocumentPackageCompletion_Failed => {
                    return Err(platform(
                        status.PackageStatus.0.into(),
                        status.PackageStatus.message(),
                    ));
                }
                // Another page.
                _ => {}
            }
        }
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        // SAFETY: the cookie is from this source. A job that is gone has
        // forgotten the listener already.
        let _ = unsafe { self.source.Unadvise(self.cookie) };
    }
}

#[implement(IPrintDocumentPackageStatusEvent)]
struct Listener(mpsc::Sender<PrintDocumentPackageStatus>);

impl IPrintDocumentPackageStatusEvent_Impl for Listener_Impl {
    fn PackageStatusUpdated(&self, status: *const PrintDocumentPackageStatus) -> Result<()> {
        // SAFETY: Windows passes null or a status that lives through the call.
        if let Some(status) = unsafe { status.as_ref() } {
            // Fails when nobody waits any more.
            let _ = self.0.send(*status);
        }
        Ok(())
    }
}

/// The interface is one that scripts can use too. Windows calls it directly.
impl IDispatch_Impl for Listener_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(0)
    }

    fn GetTypeInfo(&self, _index: u32, _language: u32) -> Result<ITypeInfo> {
        Err(E_NOTIMPL.into())
    }

    fn GetIDsOfNames(
        &self,
        _reserved: *const GUID,
        _names: *const PCWSTR,
        _count: u32,
        _language: u32,
        _ids: *mut i32,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Invoke(
        &self,
        _member: i32,
        _reserved: *const GUID,
        _language: u32,
        _flags: DISPATCH_FLAGS,
        _arguments: *const DISPPARAMS,
        _result: *mut VARIANT,
        _exception: *mut EXCEPINFO,
        _wrong: *mut u32,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
