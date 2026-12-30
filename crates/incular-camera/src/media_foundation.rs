//! The functions of Media Foundation, found while the app runs: Windows N and
//! some servers come without it, and an app that is linked to it would not
//! even start there. Its objects are COM's and need no linking.

use std::{ffi::c_void, sync::OnceLock};
use windows::{
    Win32::{
        Foundation::{ERROR_MOD_NOT_FOUND, HMODULE},
        Media::MediaFoundation::{
            IMFActivate, IMFAttributes, IMFMediaSource, IMFMediaType, IMFSourceReader, MF_VERSION,
            MFSTARTUP_LITE,
        },
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{HRESULT, Interface as _, PCSTR, PCWSTR, Result, s, w},
};

/// A function that makes an object.
type Create<T> = unsafe extern "system" fn(*mut Option<T>) -> HRESULT;
type CreateAttributes = unsafe extern "system" fn(*mut Option<IMFAttributes>, u32) -> HRESULT;
type EnumSources =
    unsafe extern "system" fn(*mut c_void, *mut *mut Option<IMFActivate>, *mut u32) -> HRESULT;
type CreateSource = unsafe extern "system" fn(*mut c_void, *mut Option<IMFMediaSource>) -> HRESULT;
type CreateReader =
    unsafe extern "system" fn(*mut c_void, *mut c_void, *mut Option<IMFSourceReader>) -> HRESULT;

pub(crate) struct MediaFoundation {
    create_attributes: CreateAttributes,
    create_media_type: Create<IMFMediaType>,
    enum_device_sources: EnumSources,
    create_device_source: CreateSource,
    create_source_reader: CreateReader,
}

/// Loads and starts it once.
///
/// # Errors
///
/// `ERROR_MOD_NOT_FOUND` where Windows has none.
pub(crate) fn media_foundation() -> Result<&'static MediaFoundation> {
    static LOADED: OnceLock<Option<MediaFoundation>> = OnceLock::new();
    LOADED
        .get_or_init(MediaFoundation::load)
        .as_ref()
        .ok_or_else(|| ERROR_MOD_NOT_FOUND.to_hresult().into())
}

fn library(name: PCWSTR) -> Option<HMODULE> {
    // SAFETY: a library of Windows itself, which stays loaded.
    unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()
}

/// # Safety
///
/// `F` must be the type of the function's pointer.
unsafe fn function<F: Copy>(library: HMODULE, name: PCSTR) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    // SAFETY: a loaded library. The caller knows the type, and all pointers to
    // functions have the same size.
    unsafe {
        let found = GetProcAddress(library, name)?;
        Some(std::mem::transmute_copy(&found))
    }
}

impl MediaFoundation {
    fn load() -> Option<Self> {
        type Start = unsafe extern "system" fn(u32, u32) -> HRESULT;
        let platform = library(w!("mfplat.dll"))?;
        let devices = library(w!("mf.dll"))?;
        let readers = library(w!("mfreadwrite.dll"))?;
        // SAFETY: the types are those of the headers.
        unsafe {
            let start: Start = function(platform, s!("MFStartup"))?;
            let this = Self {
                create_attributes: function(platform, s!("MFCreateAttributes"))?,
                create_media_type: function(platform, s!("MFCreateMediaType"))?,
                enum_device_sources: function(devices, s!("MFEnumDeviceSources"))?,
                create_device_source: function(devices, s!("MFCreateDeviceSource"))?,
                create_source_reader: function(readers, s!("MFCreateSourceReaderFromMediaSource"))?,
            };
            // What fails here fails again in the calls that need it.
            let _ = start(MF_VERSION, MFSTARTUP_LITE);
            Some(this)
        }
    }

    pub(crate) fn attributes(
        &self,
        set: impl FnOnce(&IMFAttributes) -> Result<()>,
    ) -> Result<IMFAttributes> {
        let attributes = created(|attributes| {
            // SAFETY: the pointer leads to a value that outlives the call.
            unsafe { (self.create_attributes)(attributes, 2) }
        })?;
        set(&attributes)?;
        Ok(attributes)
    }

    pub(crate) fn media_type(&self) -> Result<IMFMediaType> {
        // SAFETY: as above.
        created(|kind| unsafe { (self.create_media_type)(kind) })
    }

    /// Those with these attributes, each on its own.
    pub(crate) fn device_sources(&self, attributes: &IMFAttributes) -> Result<Vec<IMFActivate>> {
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        // SAFETY: a success returns an array of `count` objects in COM's
        // memory, which are taken out of it before it is freed.
        unsafe {
            (self.enum_device_sources)(attributes.as_raw(), &raw mut list, &raw mut count).ok()?;
            let found = (0..count as usize)
                .filter_map(|index| list.add(index).read())
                .collect();
            windows::Win32::System::Com::CoTaskMemFree(Some(list.cast_const().cast()));
            Ok(found)
        }
    }

    pub(crate) fn device_source(&self, attributes: &IMFAttributes) -> Result<IMFMediaSource> {
        // SAFETY: a live object, and a value that outlives the call.
        created(|source| unsafe { (self.create_device_source)(attributes.as_raw(), source) })
    }

    pub(crate) fn source_reader(
        &self,
        source: &IMFMediaSource,
        attributes: &IMFAttributes,
    ) -> Result<IMFSourceReader> {
        // SAFETY: as above.
        created(|reader| unsafe {
            (self.create_source_reader)(source.as_raw(), attributes.as_raw(), reader)
        })
    }
}

fn created<T>(create: impl FnOnce(*mut Option<T>) -> HRESULT) -> Result<T> {
    let mut object = None;
    create(&raw mut object).ok()?;
    Ok(object.expect("a success returns it"))
}
