//! A minimal binding to the system FXC (`d3dcompiler_47.dll`).
//!
//! The build script compiles the built-in shaders with it. The renderer
//! includes it only when the build host had no FXC: naming `D3DCompile` makes
//! an app load the 4.5 MB compiler at startup.

use std::ffi::{CStr, c_void};

#[repr(C)]
struct BlobVtbl {
    _query_interface: usize,
    _add_ref: usize,
    release: unsafe extern "system" fn(*mut Blob) -> u32,
    buffer_pointer: unsafe extern "system" fn(*mut Blob) -> *mut c_void,
    buffer_size: unsafe extern "system" fn(*mut Blob) -> usize,
}
#[repr(C)]
struct Blob {
    vtbl: *const BlobVtbl,
}

#[link(name = "d3dcompiler_47", kind = "raw-dylib")]
unsafe extern "system" {
    #[allow(clippy::too_many_arguments)]
    fn D3DCompile(
        source: *const c_void,
        source_len: usize,
        source_name: *const i8,
        defines: *const c_void,
        include: *mut c_void,
        entry: *const i8,
        target: *const i8,
        flags1: u32,
        flags2: u32,
        code: *mut *mut c_void,
        errors: *mut *mut c_void,
    ) -> i32;
}

/// Copies a blob's bytes and releases it.
fn take(blob: *mut c_void) -> Vec<u8> {
    let blob = blob.cast::<Blob>();
    // SAFETY: `blob` is a live ID3DBlob returned by D3DCompile; its
    // buffer stays valid until the Release below.
    unsafe {
        let vtbl = &*(*blob).vtbl;
        let data = (vtbl.buffer_pointer)(blob).cast::<u8>();
        let bytes = std::slice::from_raw_parts(data, (vtbl.buffer_size)(blob)).to_vec();
        (vtbl.release)(blob);
        bytes
    }
}

pub(crate) fn compile(source: &[u8], entry: &CStr, profile: &CStr) -> Result<Vec<u8>, String> {
    let (mut code, mut errors) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: the source slice and C strings outlive the call, and the
    // out pointers are valid.
    let result = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            entry.as_ptr(),
            profile.as_ptr(),
            0,
            0,
            &mut code,
            &mut errors,
        )
    };
    let messages = (!errors.is_null()).then(|| take(errors));
    if result < 0 || code.is_null() {
        let text = messages.map(|m| String::from_utf8_lossy(&m).into_owned());
        return Err(format!(
            "D3DCompile failed ({result:#x}): {}",
            text.unwrap_or_default()
        ));
    }
    Ok(take(code))
}
