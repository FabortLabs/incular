//! Background work on macOS, which starts no app for it: tasks run while the
//! app does, and the system holds back from an app that is at work.

use incular_platform::{
    CapabilitySupport, application_data_local_directory,
    background::{
        BackgroundHost, Capabilities, Clock, Conditions, FileStore, TaskLock, Work, install_host,
        is_online,
    },
    device::{DeviceError, DeviceFuture},
};
use objc2::{
    rc::Retained,
    runtime::{AnyObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSActivityOptions, NSBundle, NSProcessInfo, NSString, ns_string};
use std::sync::{Mutex, PoisonError};

/// Keeps tasks under `id`, or the id of the bundle. A program without either has
/// no name to keep them under.
pub(crate) fn install(id: Option<&str>) {
    let bundle_id = || NSBundle::mainBundle().bundleIdentifier();
    let id = id
        .map(str::to_owned)
        .or_else(|| bundle_id().map(|id| id.to_string()));
    let directory = id.as_deref().and_then(application_data_local_directory);
    install_host(
        Capabilities::new(CapabilitySupport::Supported).closed(CapabilitySupport::Unsupported),
        Clock::App,
        MacosBackground(FileStore::new(directory)),
    );
}

struct MacosBackground(FileStore);

impl BackgroundHost for MacosBackground {
    fn load(&self) -> DeviceFuture<Vec<String>> {
        self.0.load()
    }

    fn save(&self, name: &str, record: Option<String>) -> DeviceFuture<()> {
        self.0.save(name, record)
    }

    fn lock(&self, name: &str) -> DeviceFuture<Option<TaskLock>> {
        self.0.lock(name)
    }

    fn conditions(&self) -> Conditions {
        Conditions {
            network: is_online(),
            charging: is_charging(),
        }
    }

    fn finish(&self, work: &Work) -> Result<(), DeviceError> {
        let activity = Mutex::new(Some(Activity::begin(work.title())));
        work.watch(move |work| {
            if work.ended().is_some() {
                drop(
                    activity
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .take(),
                );
            }
        });
        Ok(())
    }
}

/// While it lives, macOS neither slows the app down when its windows are
/// covered, nor ends it without asking, nor falls asleep on its own.
struct Activity(Retained<ProtocolObject<dyn NSObjectProtocol>>);

// SAFETY: an opaque token that only goes back to `NSProcessInfo`, whose
// activity methods may be called on any thread.
unsafe impl Send for Activity {}

impl Activity {
    fn begin(reason: &str) -> Self {
        // An empty reason is an exception.
        let reason = if reason.is_empty() {
            "Background work"
        } else {
            reason
        };
        Self(
            NSProcessInfo::processInfo().beginActivityWithOptions_reason(
                NSActivityOptions::UserInitiated,
                &NSString::from_str(reason),
            ),
        )
    }
}

impl Drop for Activity {
    fn drop(&mut self) {
        // SAFETY: the token came from `beginActivityWithOptions:reason:`.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}

/// Whether the Mac runs on its adapter, which one without a battery always
/// does.
fn is_charging() -> bool {
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        /// The caller owns the result.
        fn IOPSCopyPowerSourcesInfo() -> *mut AnyObject;
        /// The result belongs to the system.
        fn IOPSGetProvidingPowerSourceType(snapshot: *mut AnyObject) -> *const NSString;
    }

    // SAFETY: Core Foundation objects are Objective-C objects, and this one is
    // the caller's to release.
    let Some(sources) = (unsafe { Retained::from_raw(IOPSCopyPowerSourcesInfo()) }) else {
        return true;
    };
    // SAFETY: the snapshot is live, and `CFString` is `NSString`. The result is
    // a constant or null.
    let source =
        unsafe { IOPSGetProvidingPowerSourceType(Retained::as_ptr(&sources).cast_mut()).as_ref() };
    source.is_none_or(|source| source.isEqualToString(ns_string!("AC Power")))
}
