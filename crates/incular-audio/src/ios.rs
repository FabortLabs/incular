//! `AVAudioSession`, by which iOS knows what an app does with sound. No crate
//! that Incular uses binds it, so its few messages are written out here.

use super::Queue;
use crate::MicrophoneInfo;
use block2::RcBlock;
use incular_platform::device::DeviceError;
use objc2::{
    class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{
    NSArray, NSError, NSNotification, NSNotificationCenter, NSNumber, NSString,
};
use std::{ptr::NonNull, sync::Arc};

/// `AVAudioSessionCategoryOptions`: mix with others, Bluetooth headsets, the
/// loudspeaker instead of the one at the ear, Bluetooth speakers.
const OPTIONS: usize = 0x1 | 0x4 | 0x8 | 0x20;
/// `AVAudioSessionInterruptionTypeEnded`.
const ENDED: usize = 0;

fn session() -> Retained<AnyObject> {
    // SAFETY: the signature is `AVAudioSession`'s.
    unsafe { msg_send![class!(AVAudioSession), sharedInstance] }
}

fn platform_error(error: &NSError) -> DeviceError {
    DeviceError::Platform {
        code: error.code() as i64,
        message: error.localizedDescription().to_string(),
    }
}

/// Lets the app record, which also makes its microphones known.
fn prepare(session: &AnyObject) -> Result<(), DeviceError> {
    // The constant's value is its name.
    let wanted = NSString::from_str("AVAudioSessionCategoryPlayAndRecord");
    // SAFETY: the signatures are `AVAudioSession`'s.
    unsafe {
        let now: Retained<NSString> = msg_send![session, category];
        if now == wanted {
            return Ok(());
        }
        let set: Result<(), Retained<NSError>> =
            msg_send![session, setCategory: &*wanted, withOptions: OPTIONS, error: _];
        set.map_err(|error| platform_error(&error))
    }
}

/// The ports that could be the input, the current one first. Before the app
/// records for the first time, iOS names none.
fn ports(session: &AnyObject) -> Vec<Retained<AnyObject>> {
    // SAFETY: the signatures are `AVAudioSession`'s and those of its route.
    unsafe {
        let ports: Option<Retained<NSArray<AnyObject>>> = msg_send![session, availableInputs];
        let mut ports = ports.map(|ports| ports.to_vec()).unwrap_or_default();
        let route: Retained<AnyObject> = msg_send![session, currentRoute];
        let current: Retained<NSArray<AnyObject>> = msg_send![&route, inputs];
        if let Some(current) = current.to_vec().first() {
            let current = port_id(current);
            ports.sort_by_key(|port| port_id(port) != current);
        }
        ports
    }
}

fn port_id(port: &AnyObject) -> String {
    // SAFETY: the signature is `AVAudioSessionPortDescription`'s.
    let id: Retained<NSString> = unsafe { msg_send![port, UID] };
    id.to_string()
}

pub(super) fn microphones() -> Result<Vec<MicrophoneInfo>, DeviceError> {
    autoreleasepool(|_| {
        let session = session();
        let mut found: Vec<_> = ports(&session)
            .iter()
            .map(|port| {
                // SAFETY: the signature is `AVAudioSessionPortDescription`'s.
                let name: Retained<NSString> = unsafe { msg_send![port, portName] };
                MicrophoneInfo::new(port_id(port), name.to_string())
            })
            .collect();
        // SAFETY: the signature is `AVAudioSession`'s.
        let has_one: bool = unsafe { msg_send![&session, isInputAvailable] };
        if found.is_empty() && has_one {
            found.push(MicrophoneInfo::new("", "Microphone"));
        }
        Ok(found)
    })
}

/// Arranges the session, and picks the microphone with this id.
pub(super) fn start_recording(microphone: Option<&str>) -> Result<(), DeviceError> {
    autoreleasepool(|_| {
        let session = session();
        prepare(&session)?;
        let port = match microphone {
            Some(id) if !id.is_empty() => Some(
                ports(&session)
                    .into_iter()
                    .find(|port| port_id(port) == id)
                    .ok_or(DeviceError::Unavailable)?,
            ),
            _ => None,
        };
        // SAFETY: the signatures are `AVAudioSession`'s.
        unsafe {
            let set: Result<(), Retained<NSError>> =
                msg_send![&session, setPreferredInput: port.as_deref(), error: _];
            set.map_err(|error| platform_error(&error))?;
            activate(&session).map_err(|error| platform_error(&error))
        }
    })
}

/// # Safety
///
/// `session` is the `AVAudioSession`.
unsafe fn activate(session: &AnyObject) -> Result<(), Retained<NSError>> {
    // SAFETY: the signature is `AVAudioSession`'s.
    unsafe { msg_send![session, setActive: true, error: _] }
}

/// Goes on after a phone call or an alarm, which stop the app's sound.
pub(super) struct Watch(Retained<ProtocolObject<dyn NSObjectProtocol>>);

// SAFETY: the center may be told from any thread.
unsafe impl Send for Watch {}
// SAFETY: as above.
unsafe impl Sync for Watch {}

impl Watch {
    pub(super) fn new(queue: &Arc<Queue>) -> Self {
        let queue = Arc::downgrade(queue);
        let ended = RcBlock::new(move |notification: NonNull<NSNotification>| {
            // SAFETY: the center hands over a live notification.
            let info = unsafe { notification.as_ref() }.userInfo();
            // The constants' values are their names.
            let key = NSString::from_str("AVAudioSessionInterruptionTypeKey");
            let kind = info.and_then(|info| info.objectForKey(&key));
            let kind = kind.and_then(|kind| kind.downcast::<NSNumber>().ok());
            if kind.is_some_and(|kind| kind.as_usize() == ENDED)
                && let Some(queue) = queue.upgrade()
            {
                // SAFETY: the shared session.
                let _ = unsafe { activate(&session()) };
                queue.go_on();
            }
        });
        let name = NSString::from_str("AVAudioSessionInterruptionNotification");
        // SAFETY: the block may run on any thread, and takes what the center
        // hands it.
        Self(unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(&name),
                None,
                None,
                &ended,
            )
        })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let observer: &AnyObject = self.0.as_ref();
        // SAFETY: what the center returned.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(observer) };
    }
}
