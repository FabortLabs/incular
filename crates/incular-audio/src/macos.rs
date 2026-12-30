//! Which microphones a Mac has. It has no session to arrange.

use super::{Queue, queue::Fail};
use crate::{MicrophoneInfo, MicrophoneOptions};
use incular_platform::device::DeviceError;
use objc2::rc::autoreleasepool;
use objc2_av_foundation::{AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_foundation::CFString;
use std::{
    collections::BTreeMap,
    ffi::c_void,
    ptr::null_mut,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// The one that the system prefers comes first. Their ids are those of Core
/// Audio.
#[allow(clippy::unnecessary_wraps, reason = "iOS can fail")]
pub(super) fn microphones() -> Result<Vec<MicrophoneInfo>, DeviceError> {
    Ok(autoreleasepool(|_| {
        // SAFETY: plain queries with a constant of AVFoundation.
        unsafe {
            let Some(audio) = AVMediaTypeAudio else {
                return Vec::new();
            };
            #[allow(
                deprecated,
                reason = "its successor wants to know every kind of microphone by name"
            )]
            let mut devices = AVCaptureDevice::devicesWithMediaType(audio).to_vec();
            if let Some(preferred) = AVCaptureDevice::defaultDeviceWithMediaType(audio) {
                devices.sort_by_key(|device| device.uniqueID() != preferred.uniqueID());
            }
            let infos = devices.iter().map(|device| {
                MicrophoneInfo::new(
                    device.uniqueID().to_string(),
                    device.localizedName().to_string(),
                )
            });
            infos.collect()
        }
    }))
}

/// Nothing to put back.
pub(super) struct Recording;

pub(super) fn start_recording(
    options: &MicrophoneOptions,
) -> Result<(MicrophoneInfo, Recording), DeviceError> {
    let info = options.choose(microphones()?);
    Ok((info.ok_or(DeviceError::Unavailable)?, Recording))
}

/// `AudioObjectPropertyAddress`.
#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

impl Address {
    const fn global(selector: &[u8; 4]) -> Self {
        Self {
            selector: u32::from_be_bytes(*selector),
            scope: u32::from_be_bytes(*b"glob"),
            element: 0,
        }
    }
}

type OnChange = unsafe extern "C" fn(u32, u32, *const Address, *mut c_void) -> i32;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn AudioObjectAddPropertyListener(
        object: u32,
        address: *const Address,
        listener: OnChange,
        client: *mut c_void,
    ) -> i32;
    fn AudioObjectRemovePropertyListener(
        object: u32,
        address: *const Address,
        listener: OnChange,
        client: *mut c_void,
    ) -> i32;
}

/// `kAudioObjectSystemObject`.
const SYSTEM: u32 = 1;
/// `kAudioHardwarePropertyTranslateUIDToDevice`.
static DEVICE_WITH_ID: Address = Address::global(b"uidd");
/// `kAudioDevicePropertyDeviceIsAlive`.
static IS_ALIVE: Address = Address::global(b"livn");

/// The open microphones by number. Core Audio may still call for one that is
/// gone, so it gets only the number.
struct Known {
    next: usize,
    open: BTreeMap<usize, Fail>,
}

static KNOWN: Mutex<Known> = Mutex::new(Known {
    next: 1,
    open: BTreeMap::new(),
});

fn known() -> MutexGuard<'static, Known> {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A `u32` that Core Audio tells of an object.
fn number(object: u32, address: &Address, of: Option<&CFString>) -> Option<u32> {
    let of = of.map(|text| &raw const *text);
    let qualifier = of.as_ref().map(|of| &raw const *of);
    let (mut value, mut size) = (0_u32, 4);
    // SAFETY: the property takes a `CFStringRef` or nothing, and is a `u32`.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            &raw const *address,
            qualifier.map_or(0, |_| size_of::<*const CFString>() as u32),
            qualifier.map_or(null_mut(), |of| of.cast_mut().cast()),
            &raw mut size,
            (&raw mut value).cast(),
        )
    };
    (status == 0).then_some(value)
}

unsafe extern "C" fn on_change(
    device: u32,
    _count: u32,
    _addresses: *const Address,
    client: *mut c_void,
) -> i32 {
    if number(device, &IS_ALIVE, None) != Some(1) {
        // Not under the lock: the app may drop the microphone right here.
        let fail = known().open.get(&client.addr()).cloned();
        if let Some(fail) = fail {
            fail(DeviceError::Unavailable);
        }
    }
    0
}

/// Notices that someone pulled out the microphone, of which the queue says
/// nothing. Nothing interrupts a Mac's sound.
pub(super) struct Watch(Option<(u32, usize)>);

impl Watch {
    pub(super) const fn sound(_queue: &Arc<Queue>) -> Self {
        Self(None)
    }

    pub(super) fn microphone(
        queue: &Arc<Queue>,
        info: &MicrophoneInfo,
        _options: &MicrophoneOptions,
    ) -> Self {
        let id = CFString::from_str(info.id());
        let device = number(SYSTEM, &DEVICE_WITH_ID, Some(&id)).filter(|device| *device != 0);
        let Some(device) = device else {
            // It went away just now.
            queue.fail(DeviceError::Unavailable);
            return Self(None);
        };
        let client = {
            let mut known = known();
            let client = known.next;
            known.next += 1;
            known.open.insert(client, queue.failure());
            client
        };
        // SAFETY: the listener takes any number, from any thread.
        let status = unsafe {
            AudioObjectAddPropertyListener(
                device,
                &raw const IS_ALIVE,
                on_change,
                std::ptr::without_provenance_mut(client),
            )
        };
        if status != 0 || number(device, &IS_ALIVE, None) != Some(1) {
            queue.fail(DeviceError::Unavailable);
        }
        Self(Some((device, client)))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some((device, client)) = self.0 {
            // SAFETY: as when it was added.
            unsafe {
                AudioObjectRemovePropertyListener(
                    device,
                    &raw const IS_ALIVE,
                    on_change,
                    std::ptr::without_provenance_mut(client),
                );
            }
            known().open.remove(&client);
        }
    }
}
