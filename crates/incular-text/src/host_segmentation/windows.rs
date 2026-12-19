//! Boundaries from the system ICU of Windows 10 version 1903 or later, which
//! iterates UTF-8 natively.

use std::ptr;

use windows_sys::Win32::Globalization::{
    UBRK_LINE, UBRK_WORD, ubrk_close, ubrk_first, ubrk_next, ubrk_open, ubrk_setUText, utext_close,
    utext_openUTF8,
};

use super::Unit;

pub(super) fn boundaries(text: &str, unit: Unit) -> Option<Vec<usize>> {
    let kind = match unit {
        Unit::Word => UBRK_WORD,
        Unit::Line => UBRK_LINE,
    };
    // ICU returns native UTF-8 byte offsets as signed 32-bit indices.
    let length = i32::try_from(text.len()).ok()?;
    let mut status = 0;
    // SAFETY: ICU borrows the live UTF-8 slice with an explicit length. It
    // accepts null text for the initial empty break iterator. setUText clones
    // the UText handle, so the original can close before iteration. The clone
    // closes with the iterator before the borrowed slice goes out of scope.
    unsafe {
        let input = utext_openUTF8(
            ptr::null_mut(),
            text.as_ptr(),
            i64::from(length),
            &mut status,
        );
        if input.is_null() {
            return None;
        }
        let iter = ubrk_open(kind, c"root".as_ptr().cast(), ptr::null(), 0, &mut status);
        if iter.is_null() {
            utext_close(input);
            return None;
        }
        ubrk_setUText(iter, input, &mut status);
        utext_close(input);
        let result = (status <= 0).then(|| {
            let mut offsets = Vec::new();
            let mut position = ubrk_first(iter);
            while position >= 0 {
                offsets.push(position as usize);
                position = ubrk_next(iter);
            }
            offsets
        });
        ubrk_close(iter);
        result
    }
}
