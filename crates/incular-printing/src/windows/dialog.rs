//! The print window itself, and what the user chose in it.

use super::Owner;
use crate::layout::Size;
use std::{mem, ptr, slice};
use windows::{
    Win32::{
        Foundation::{E_UNEXPECTED, GlobalFree, HGLOBAL, HWND},
        Graphics::Gdi::{
            DEVMODEW, DeleteDC, GetDeviceCaps, HDC, LOGPIXELSX, LOGPIXELSY, PHYSICALHEIGHT,
            PHYSICALWIDTH,
        },
        System::Memory::{GlobalLock, GlobalUnlock},
        UI::Controls::Dialogs::{
            DEVNAMES, PD_HIDEPRINTTOFILE, PD_NOCURRENTPAGE, PD_NOSELECTION, PD_PAGENUMS,
            PD_RESULT_PRINT, PD_RETURNIC, PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGEXW,
            PRINTPAGERANGE, PrintDlgExW, START_PAGE_GENERAL,
        },
    },
    core::{Error, HSTRING, PCWSTR, Result},
};

/// What the user chose before they pressed Print.
pub(super) struct Choice {
    pub(super) printer: HSTRING,
    pub(super) settings: Settings,
    /// First and last pages, from 1. None for the whole document.
    pub(super) ranges: Vec<(u32, u32)>,
    /// In the 96ths of an inch that Direct2D uses, already in the chosen
    /// orientation.
    pub(super) paper: Size,
}

/// A copy of the printer's `DEVMODEW`: paper, orientation, copies, colour,
/// sides, and what only its driver understands.
pub(super) struct Settings {
    /// As words, so that the structure is aligned.
    words: Vec<u64>,
    len: usize,
}

impl Settings {
    pub(super) fn as_ptr(&self) -> *const DEVMODEW {
        self.words.as_ptr().cast()
    }

    /// In bytes.
    pub(super) const fn len(&self) -> usize {
        self.len
    }
}

/// How many separate ranges, as in "1-3, 7", the user may write.
const RANGES: usize = 32;

/// Shows the window until the user closes it. `None` if they do not print.
pub(super) fn ask(owner: Owner, pages: u32) -> Result<Option<Choice>> {
    let mut ranges = [PRINTPAGERANGE::default(); RANGES];
    let mut answer = Answer(PRINTDLGEXW {
        lStructSize: size_of::<PRINTDLGEXW>() as u32,
        hwndOwner: HWND(owner.0 as *mut _),
        // Copies stay with the settings, for the driver to make. The device
        // context is only to measure the paper.
        Flags: PD_RETURNIC
            | PD_USEDEVMODECOPIESANDCOLLATE
            | PD_NOSELECTION
            | PD_NOCURRENTPAGE
            | PD_HIDEPRINTTOFILE,
        nMaxPageRanges: RANGES as u32,
        lpPageRanges: ranges.as_mut_ptr(),
        nMinPage: 1,
        nMaxPage: pages.max(1),
        nCopies: 1,
        nStartPage: START_PAGE_GENERAL,
        ..Default::default()
    });
    // SAFETY: the structure says its size, `ranges` has room for as many as it
    // says, and both outlive the call. This thread has a COM apartment.
    unsafe { PrintDlgExW(&raw mut answer.0) }?;
    if answer.0.dwResultAction != PD_RESULT_PRINT {
        return Ok(None);
    }
    let count = if answer.0.Flags.contains(PD_PAGENUMS) {
        (answer.0.nPageRanges as usize).min(RANGES)
    } else {
        0
    };
    Ok(Some(Choice {
        printer: printer(answer.0.hDevNames)?,
        settings: settings(answer.0.hDevMode)?,
        ranges: ranges[..count]
            .iter()
            .map(|range| (range.nFromPage, range.nToPage))
            .collect(),
        paper: paper(answer.0.hDC)?,
    }))
}

/// Frees what the window left in the structure.
struct Answer(PRINTDLGEXW);

impl Drop for Answer {
    fn drop(&mut self) {
        // SAFETY: the window gave these to the caller, and nothing else has
        // them. All ignore null, and a failure would leave nothing to do.
        unsafe {
            if !self.0.hDC.is_invalid() {
                let _ = DeleteDC(self.0.hDC);
            }
            for memory in [self.0.hDevMode, self.0.hDevNames] {
                if !memory.is_invalid() {
                    let _ = GlobalFree(Some(memory));
                }
            }
        }
    }
}

/// Reads global memory in place.
fn read<T>(memory: HGLOBAL, read: impl FnOnce(*const u8) -> T) -> Result<T> {
    // SAFETY: a handle of the print window, or null, which fails.
    let bytes = unsafe { GlobalLock(memory) };
    if bytes.is_null() {
        return Err(Error::from_thread());
    }
    let value = read(bytes.cast_const().cast());
    // SAFETY: locked above. The result only tells whether another lock is left.
    let _ = unsafe { GlobalUnlock(memory) };
    Ok(value)
}

fn printer(names: HGLOBAL) -> Result<HSTRING> {
    read(names, |bytes| {
        // SAFETY: the memory begins with this structure, whose offsets count
        // UTF-16 units from its start and lead to strings that end in a zero.
        unsafe {
            let offset = ptr::read_unaligned(bytes.cast::<DEVNAMES>()).wDeviceOffset;
            PCWSTR(bytes.cast::<u16>().add(offset.into())).to_hstring()
        }
    })
}

fn settings(mode: HGLOBAL) -> Result<Settings> {
    read(mode, |bytes| {
        // SAFETY: the memory begins with this structure. The driver's own part
        // follows it, as long as it says.
        unsafe {
            let mode = bytes.cast::<DEVMODEW>();
            let len = usize::from((&raw const (*mode).dmSize).read_unaligned())
                + usize::from((&raw const (*mode).dmDriverExtra).read_unaligned());
            let mut words = vec![0_u64; len.div_ceil(mem::size_of::<u64>())];
            slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), len)
                .copy_from_slice(slice::from_raw_parts(bytes, len));
            Settings { words, len }
        }
    })
}

fn paper(context: HDC) -> Result<Size> {
    const UNITS_PER_INCH: f32 = 96.0;
    // SAFETY: a context of the print window, or null, which answers 0.
    let [width, height, across, down] = [PHYSICALWIDTH, PHYSICALHEIGHT, LOGPIXELSX, LOGPIXELSY]
        .map(|index| unsafe { GetDeviceCaps(Some(context), index) });
    if [width, height, across, down]
        .iter()
        .any(|&value| value <= 0)
    {
        return Err(E_UNEXPECTED.into());
    }
    Ok(Size {
        width: width as f32 * UNITS_PER_INCH / across as f32,
        height: height as f32 * UNITS_PER_INCH / down as f32,
    })
}
