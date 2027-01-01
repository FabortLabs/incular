//! `AVAudioSession`, by which iOS knows what an app does with sound. No crate
//! that Incular uses binds it, so its few messages are written out here.

use super::Queue;
use crate::{MicrophoneInfo, MicrophoneOptions};
use block2::RcBlock;
use incular_platform::device::{DeviceError, spawn_blocking};
use objc2::{
    class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{
    NSArray, NSError, NSNotification, NSNotificationCenter, NSNumber, NSString,
};
use std::{
    ptr::NonNull,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

/// `AVAudioSessionCategoryOptions`: mix with others, Bluetooth headsets, the
/// loudspeaker instead of the one at the ear, Bluetooth speakers.
const OPTIONS: usize = 0x1 | 0x4 | 0x8 | 0x20;
/// `AVAudioSessionInterruptionTypeBegan`; 0 is that it ended.
const BEGAN: usize = 1;
// The values of these constants are their names.
const PLAY_AND_RECORD: &str = "AVAudioSessionCategoryPlayAndRecord";
const INTERRUPTION: &str = "AVAudioSessionInterruptionNotification";
const ROUTE_CHANGE: &str = "AVAudioSessionRouteChangeNotification";
const SERVICES_RESET: &str = "AVAudioSessionMediaServicesWereResetNotification";
const APP_IS_BACK: &str = "UIApplicationDidBecomeActiveNotification";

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

/// The open microphones, and how the session was before the first of them.
struct Users {
    count: usize,
    before: Option<(String, usize)>,
}

static USERS: Mutex<Users> = Mutex::new(Users {
    count: 0,
    before: None,
});

fn users() -> MutexGuard<'static, Users> {
    USERS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn set_category(session: &AnyObject, category: &str, options: usize) -> Result<(), DeviceError> {
    let category = NSString::from_str(category);
    // SAFETY: the signature is `AVAudioSession`'s.
    let set: Result<(), Retained<NSError>> =
        unsafe { msg_send![session, setCategory: &*category, withOptions: options, error: _] };
    set.map_err(|error| platform_error(&error))
}

/// Keeps the session ready to record, which also makes the app's microphones
/// known. The last one puts it back, because Bluetooth headphones play like a
/// telephone as long as an app may record.
pub(super) struct Recording(());

impl Recording {
    fn new(session: &AnyObject) -> Result<Self, DeviceError> {
        let mut users = users();
        // SAFETY: the signatures are `AVAudioSession`'s.
        let (now, options): (Retained<NSString>, usize) = unsafe {
            (
                msg_send![session, category],
                msg_send![session, categoryOptions],
            )
        };
        let now = now.to_string();
        if now != PLAY_AND_RECORD {
            set_category(session, PLAY_AND_RECORD, OPTIONS)?;
            users.before = Some((now, options));
        }
        users.count += 1;
        Ok(Self(()))
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        let mut users = users();
        users.count -= 1;
        if users.count == 0
            && let Some((category, options)) = users.before.take()
        {
            autoreleasepool(|_| {
                if let Err(error) = set_category(&session(), &category, options) {
                    tracing::warn!("cannot put the audio session back: {error}");
                }
            });
        }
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

/// Arranges the session, and picks the microphone.
pub(super) fn start_recording(
    options: &MicrophoneOptions,
) -> Result<(MicrophoneInfo, Recording), DeviceError> {
    autoreleasepool(|_| {
        let session = session();
        // First, because iOS names no microphones before.
        let recording = Recording::new(&session)?;
        // It had no id yet when the app asked.
        let id = options.id.as_deref().filter(|id| !id.is_empty());
        let port = match id {
            Some(id) => Some(
                ports(&session)
                    .into_iter()
                    .find(|port| port_id(port) == id)
                    .ok_or(DeviceError::Unavailable)?,
            ),
            None => None,
        };
        // SAFETY: the signatures are `AVAudioSession`'s.
        unsafe {
            let set: Result<(), Retained<NSError>> =
                msg_send![&session, setPreferredInput: port.as_deref(), error: _];
            set.map_err(|error| platform_error(&error))?;
            activate(&session).map_err(|error| platform_error(&error))?;
        }
        // The current one comes first, and that is now the wanted one.
        let mut known = microphones()?;
        let index = id.and_then(|id| known.iter().position(|known| known.id() == id));
        let index = index.unwrap_or(0);
        if index >= known.len() {
            return Err(DeviceError::Unavailable);
        }
        Ok((known.swap_remove(index), recording))
    })
}

/// # Safety
///
/// `session` is the `AVAudioSession`.
unsafe fn activate(session: &AnyObject) -> Result<(), Retained<NSError>> {
    // SAFETY: the signature is `AVAudioSession`'s.
    unsafe { msg_send![session, setActive: true, error: _] }
}

/// Goes on after a phone call or an alarm, and after iOS froze the app, all of
/// which stop its sound. Where that fails, the app hears of it.
pub(super) struct Watch(Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>);

// SAFETY: the center may be told from any thread.
unsafe impl Send for Watch {}
// SAFETY: as above.
unsafe impl Sync for Watch {}

/// Not on the thread that brings a notification, which is often the main one.
fn go_on(queue: &Arc<Queue>, is_interrupted: &Arc<AtomicBool>) {
    let (queue, is_interrupted) = (queue.clone(), is_interrupted.clone());
    drop(spawn_blocking(move || {
        if !queue.is_wanted() {
            // An active session could stop the music of another app.
            is_interrupted.store(false, Ordering::Relaxed);
            return Ok(());
        }
        // SAFETY: the shared session.
        let active = autoreleasepool(|_| unsafe { activate(&session()) })
            .map_err(|error| platform_error(&error));
        match active.and_then(|()| queue.start()) {
            Ok(()) => is_interrupted.store(false, Ordering::Relaxed),
            // The call still goes on. Its end brings the next try.
            Err(error) if is_interrupted.load(Ordering::Relaxed) => {
                tracing::debug!("cannot go on with the sound yet: {error}");
            }
            Err(error) => queue.fail(error),
        }
        Ok(())
    }));
}

impl Watch {
    pub(super) fn sound(queue: &Arc<Queue>) -> Self {
        let is_interrupted = Arc::new(AtomicBool::new(false));
        let interrupted = is_interrupted.clone();
        let mut watch = Self(Vec::new());
        watch.on(INTERRUPTION, queue, move |queue, notification| {
            let number = |key| {
                let value = notification.userInfo()?;
                let value = value.objectForKey(&*NSString::from_str(key))?;
                Some(value.downcast::<NSNumber>().ok()?.as_usize())
            };
            if number("AVAudioSessionInterruptionTypeKey") == Some(BEGAN) {
                interrupted.store(true, Ordering::Relaxed);
                // iOS froze the app, and tells only now that it runs again.
                if number("AVAudioSessionInterruptionWasSuspendedKey").is_none_or(|was| was == 0) {
                    return;
                }
            }
            go_on(queue, &interrupted);
        });
        // Not every interruption has an end that iOS tells. Starting what runs
        // changes nothing.
        watch.on(APP_IS_BACK, queue, move |queue, _| {
            go_on(queue, &is_interrupted);
        });
        watch.on(SERVICES_RESET, queue, |queue, _| {
            queue.fail(DeviceError::Unavailable);
        });
        watch
    }

    pub(super) fn microphone(
        queue: &Arc<Queue>,
        info: &MicrophoneInfo,
        options: &MicrophoneOptions,
    ) -> Self {
        let mut watch = Self::sound(queue);
        // iOS would go on with another one than the app chose.
        if options.id.as_deref().is_some_and(|id| !id.is_empty()) {
            let id = info.id().to_owned();
            watch.on(ROUTE_CHANGE, queue, move |queue, _| {
                if !is_input(&id) {
                    queue.fail(DeviceError::Unavailable);
                }
            });
        }
        watch
    }

    fn on(
        &mut self,
        name: &str,
        queue: &Arc<Queue>,
        then: impl Fn(&Arc<Queue>, &NSNotification) + 'static,
    ) {
        let queue = Arc::downgrade(queue);
        let block = RcBlock::new(move |notification: NonNull<NSNotification>| {
            if let Some(queue) = queue.upgrade() {
                // SAFETY: the center hands over a live notification.
                then(&queue, unsafe { notification.as_ref() });
            }
        });
        // SAFETY: the block may run on any thread, and takes what the center
        // hands it.
        self.0.push(unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(&NSString::from_str(name)),
                None,
                None,
                &block,
            )
        });
    }
}

/// Whether the session hears this port now.
fn is_input(id: &str) -> bool {
    autoreleasepool(|_| {
        // SAFETY: the signatures are `AVAudioSession`'s and those of its route.
        let inputs: Retained<NSArray<AnyObject>> = unsafe {
            let route: Retained<AnyObject> = msg_send![&session(), currentRoute];
            msg_send![&route, inputs]
        };
        inputs.iter().any(|port| port_id(&port) == id)
    })
}

impl Drop for Watch {
    fn drop(&mut self) {
        for observer in &self.0 {
            let observer: &AnyObject = observer.as_ref();
            // SAFETY: what the center returned.
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(observer) };
        }
    }
}
