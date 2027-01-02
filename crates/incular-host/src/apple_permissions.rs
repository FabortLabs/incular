//! The permission prompts of iOS and macOS, each from the framework that
//! guards the feature.
//!
//! Apple refuses an app that contains the code for a protected feature without
//! saying why in its `Info.plist`, and the system ends one that uses it so.
//! Each permission is therefore a Cargo feature, and its text is looked up
//! first.

use incular_platform::{
    device::{DeviceError, DeviceReply, post_to_ui_thread},
    permissions::{Permission, PermissionRequest, PermissionStatus, install_host},
};
#[cfg(target_os = "macos")]
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{NSBundle, NSString};

type Reply = DeviceReply<PermissionStatus>;

/// Apple's systems ask once. Later only the settings can change the answer.
#[cfg(any(
    target_os = "macos",
    feature = "permission-bluetooth",
    feature = "permission-camera",
    feature = "permission-location",
    feature = "permission-microphone",
    feature = "permission-notifications"
))]
const DENIED: PermissionStatus = PermissionStatus::Denied {
    can_ask_again: false,
};

/// Answers the application's permission requests on the main thread, where
/// `open_settings` also runs.
pub fn install_permissions(open_settings: fn(Permission, DeviceReply<()>)) {
    install_host(move |request| {
        post_to_ui_thread(move || match request {
            PermissionRequest::Status { permission, reply } => answer(permission, reply, false),
            PermissionRequest::Prompt { permission, reply } => answer(permission, reply, true),
            PermissionRequest::OpenSettings { permission, reply } => {
                open_settings(permission, reply);
            }
        });
    });
}

/// Replies with the status, after the prompt if `ask` is set and the user has
/// not answered it before.
fn answer(permission: Permission, reply: Reply, ask: bool) {
    if permission == Permission::ScreenCapture {
        // Needs neither a Cargo feature nor a text in `Info.plist`.
        reply.send(Ok(screen_capture_status(ask)));
        return;
    }
    // iOS asks at the first use itself, and macOS never.
    if matches!(permission, Permission::Biometrics | Permission::Clipboard)
        || (cfg!(target_os = "ios") && permission == Permission::Motion)
    {
        reply.send(Ok(PermissionStatus::NotRequired));
        return;
    }
    if let Err(error) = check_declared(permission) {
        reply.send(Err(error));
        return;
    }
    match (permission, ask) {
        #[cfg(feature = "permission-camera")]
        (Permission::Camera, false) => reply.send(Ok(camera::status())),
        #[cfg(feature = "permission-camera")]
        (Permission::Camera, true) => camera::prompt(reply),
        #[cfg(feature = "permission-microphone")]
        (Permission::Microphone, false) => reply.send(Ok(microphone::status())),
        #[cfg(feature = "permission-microphone")]
        (Permission::Microphone, true) => microphone::prompt(reply),
        #[cfg(feature = "permission-location")]
        (Permission::Location, false) => reply.send(location::status()),
        #[cfg(feature = "permission-location")]
        (Permission::Location, true) => location::prompt(reply),
        #[cfg(feature = "permission-notifications")]
        (Permission::Notifications, false) => notifications::status(reply),
        #[cfg(feature = "permission-notifications")]
        (Permission::Notifications, true) => notifications::prompt(reply),
        #[cfg(feature = "permission-bluetooth")]
        (Permission::Bluetooth, false) => reply.send(Ok(bluetooth::status())),
        #[cfg(feature = "permission-bluetooth")]
        (Permission::Bluetooth, true) => bluetooth::prompt(reply),
        _ => reply.send(Err(DeviceError::Unsupported)),
    }
}

/// An iPhone's app captures only itself, and the system asks each time.
#[cfg(target_os = "ios")]
const fn screen_capture_status(_ask: bool) -> PermissionStatus {
    PermissionStatus::NotRequired
}

/// macOS says only whether the app may. Its prompt leads to the settings, and
/// what the user changes there holds from the app's next start on.
#[cfg(target_os = "macos")]
fn screen_capture_status(ask: bool) -> PermissionStatus {
    if CGPreflightScreenCaptureAccess() || ask && CGRequestScreenCaptureAccess() {
        PermissionStatus::Granted
    } else if ask {
        DENIED
    } else {
        PermissionStatus::NotDetermined
    }
}

/// What the app must have for the system to answer: the Cargo feature and,
/// for all but notifications, the text of the prompt.
pub(crate) fn check_declared(permission: Permission) -> Result<(), DeviceError> {
    let (feature, add_feature, text, add_text) = match permission {
        Permission::Camera => (
            cfg!(feature = "permission-camera"),
            "the `permission-camera` feature of `incular` in Cargo.toml",
            "NSCameraUsageDescription",
            "NSCameraUsageDescription, the reason to show the user, to the app's Info.plist (for \
             iOS, `info` under [ios] in Incular.toml)",
        ),
        Permission::Microphone => (
            cfg!(feature = "permission-microphone"),
            "the `permission-microphone` feature of `incular` in Cargo.toml",
            "NSMicrophoneUsageDescription",
            "NSMicrophoneUsageDescription, the reason to show the user, to the app's Info.plist \
             (for iOS, `info` under [ios] in Incular.toml)",
        ),
        // macOS has a key of its own.
        Permission::Location if cfg!(target_os = "macos") => (
            cfg!(feature = "permission-location"),
            "the `permission-location` feature of `incular` in Cargo.toml",
            "NSLocationUsageDescription",
            "NSLocationUsageDescription, the reason to show the user, to the app's Info.plist",
        ),
        Permission::Location => (
            cfg!(feature = "permission-location"),
            "the `permission-location` feature of `incular` in Cargo.toml",
            "NSLocationWhenInUseUsageDescription",
            "NSLocationWhenInUseUsageDescription, the reason to show the user, to the app's \
             Info.plist (`info` under [ios] in Incular.toml)",
        ),
        // The notification center ends a process outside an app bundle.
        Permission::Notifications => (
            cfg!(feature = "permission-notifications"),
            "the `permission-notifications` feature of `incular` in Cargo.toml",
            "CFBundleIdentifier",
            "CFBundleIdentifier to the app's Info.plist, and run the app from its bundle",
        ),
        Permission::Bluetooth => (
            cfg!(feature = "permission-bluetooth"),
            "the `permission-bluetooth` feature of `incular` in Cargo.toml",
            "NSBluetoothAlwaysUsageDescription",
            "`bluetooth`, with the reason to show the user, to [permissions] in Incular.toml, and \
             run the app with `cargo incular`",
        ),
        _ => return Err(DeviceError::Unsupported),
    };
    let bundle = NSBundle::mainBundle();
    // An executable outside a bundle can hold an Info.plist too.
    let unbundled = permission == Permission::Notifications
        && !bundle.bundlePath().to_string().ends_with(".app");
    let add = if !feature {
        add_feature
    } else if unbundled
        || bundle
            .objectForInfoDictionaryKey(&NSString::from_str(text))
            .is_none()
    {
        add_text
    } else {
        return Ok(());
    };
    Err(DeviceError::NotDeclared { permission, add })
}

/// A reply inside a block, which Objective-C may call from any thread, but
/// only once.
#[cfg(any(
    feature = "permission-camera",
    feature = "permission-microphone",
    feature = "permission-notifications"
))]
struct OnceReply(std::cell::Cell<Option<Reply>>);

#[cfg(any(
    feature = "permission-camera",
    feature = "permission-microphone",
    feature = "permission-notifications"
))]
impl OnceReply {
    fn new(reply: Reply) -> Self {
        Self(std::cell::Cell::new(Some(reply)))
    }

    fn send(&self, status: PermissionStatus) {
        if let Some(reply) = self.0.take() {
            reply.send(Ok(status));
        }
    }
}

/// `AVCaptureDevice` guards the camera, and on macOS the microphone.
#[cfg(any(
    feature = "permission-camera",
    all(feature = "permission-microphone", target_os = "macos")
))]
mod capture {
    use super::{DENIED, OnceReply, PermissionStatus, Reply};
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaType};

    /// `media` must be video or audio.
    pub(super) fn status(media: &AVMediaType) -> PermissionStatus {
        // SAFETY: the caller passes one of the two media types this takes.
        match unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) } {
            AVAuthorizationStatus::NotDetermined => PermissionStatus::NotDetermined,
            AVAuthorizationStatus::Authorized => PermissionStatus::Granted,
            AVAuthorizationStatus::Restricted => PermissionStatus::Restricted,
            _ => DENIED,
        }
    }

    /// The system answers at once when the user already has.
    pub(super) fn prompt(media: &'static AVMediaType, reply: Reply) {
        let reply = OnceReply::new(reply);
        let answered = RcBlock::new(move |_: Bool| reply.send(status(media)));
        // SAFETY: as in `status`; the block may run on any thread.
        unsafe {
            AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &answered);
        }
    }
}

#[cfg(feature = "permission-camera")]
mod camera {
    use super::{PermissionStatus, Reply, capture};
    use objc2_av_foundation::{AVMediaType, AVMediaTypeVideo};

    fn media() -> &'static AVMediaType {
        // SAFETY: a constant string of AVFoundation, there on every system.
        unsafe { AVMediaTypeVideo }.expect("AVFoundation names its media types")
    }

    pub(super) fn status() -> PermissionStatus {
        capture::status(media())
    }

    pub(super) fn prompt(reply: Reply) {
        capture::prompt(media(), reply);
    }
}

#[cfg(all(feature = "permission-microphone", target_os = "macos"))]
mod microphone {
    use super::{PermissionStatus, Reply, capture};
    use objc2_av_foundation::{AVMediaType, AVMediaTypeAudio};

    fn media() -> &'static AVMediaType {
        // SAFETY: a constant string of AVFoundation, there on every system.
        unsafe { AVMediaTypeAudio }.expect("AVFoundation names its media types")
    }

    pub(super) fn status() -> PermissionStatus {
        capture::status(media())
    }

    pub(super) fn prompt(reply: Reply) {
        capture::prompt(media(), reply);
    }
}

/// Through `AVAudioSession`: the camera's class would oblige an app that only
/// records sound to explain the camera too.
#[cfg(all(feature = "permission-microphone", target_os = "ios"))]
mod microphone {
    use super::{DENIED, OnceReply, PermissionStatus, Reply};
    use block2::RcBlock;
    use objc2::{
        class, msg_send,
        rc::Retained,
        runtime::{AnyObject, Bool},
    };

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {}

    // `AVAudioSessionRecordPermission`.
    const UNDETERMINED: usize = u32::from_be_bytes(*b"undt") as usize;
    const GRANTED: usize = u32::from_be_bytes(*b"grnt") as usize;

    fn session() -> Retained<AnyObject> {
        // SAFETY: the signature is `AVAudioSession`'s.
        unsafe { msg_send![class!(AVAudioSession), sharedInstance] }
    }

    pub(super) fn status() -> PermissionStatus {
        // SAFETY: the signature is `AVAudioSession`'s.
        let permission: usize = unsafe { msg_send![&*session(), recordPermission] };
        match permission {
            UNDETERMINED => PermissionStatus::NotDetermined,
            GRANTED => PermissionStatus::Granted,
            _ => DENIED,
        }
    }

    /// The system answers at once when the user already has.
    pub(super) fn prompt(reply: Reply) {
        let reply = OnceReply::new(reply);
        let answered = RcBlock::new(move |_: Bool| reply.send(status()));
        // SAFETY: the signature is `AVAudioSession`'s; the block may run on
        // any thread.
        unsafe {
            let _: () = msg_send![&*session(), requestRecordPermission: &*answered];
        }
    }
}

#[cfg(feature = "permission-location")]
mod location {
    use super::{DENIED, DeviceError, PermissionStatus, Reply};
    use objc2::{
        AnyThread, define_class, msg_send,
        rc::Retained,
        runtime::{NSObject, NSObjectProtocol, ProtocolObject},
    };
    use objc2_core_location::{
        CLAccuracyAuthorization, CLAuthorizationStatus, CLLocationManager,
        CLLocationManagerDelegate,
    };
    use std::cell::RefCell;

    /// The manager must live as long as its prompt, and holds its delegate
    /// weakly.
    struct Prompt {
        manager: Retained<CLLocationManager>,
        _delegate: Retained<Delegate>,
        replies: Vec<Reply>,
    }

    thread_local! {
        static PROMPT: RefCell<Option<Prompt>> = const { RefCell::new(None) };
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "IncularLocationPermissionDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl CLLocationManagerDelegate for Delegate {
            /// Also called for a new manager, before the user answered.
            #[unsafe(method(locationManagerDidChangeAuthorization:))]
            fn changed(&self, manager: &CLLocationManager) {
                let status = read(manager);
                if status != PermissionStatus::NotDetermined {
                    // Released only at the end: this call still uses both.
                    let Some(mut prompt) = PROMPT.take() else {
                        return;
                    };
                    for reply in prompt.replies.drain(..) {
                        reply.send(Ok(status));
                    }
                }
            }
        }
    );

    fn read(manager: &CLLocationManager) -> PermissionStatus {
        // SAFETY: plain getters.
        let (status, accuracy) = unsafe {
            (
                manager.authorizationStatus(),
                manager.accuracyAuthorization(),
            )
        };
        match status {
            CLAuthorizationStatus::NotDetermined => PermissionStatus::NotDetermined,
            CLAuthorizationStatus::Restricted => PermissionStatus::Restricted,
            CLAuthorizationStatus::Denied => DENIED,
            _ if accuracy == CLAccuracyAuthorization::ReducedAccuracy => PermissionStatus::Limited,
            _ => PermissionStatus::Granted,
        }
    }

    fn manager() -> Result<Retained<CLLocationManager>, DeviceError> {
        // The getters `read` uses.
        if !objc2::available!(ios = 14.0, macos = 11.0) {
            return Err(DeviceError::Unsupported);
        }
        // SAFETY: called on the main thread, whose run loop it reports to.
        Ok(unsafe { CLLocationManager::new() })
    }

    pub(super) fn status() -> Result<PermissionStatus, DeviceError> {
        manager().map(|manager| read(&manager))
    }

    pub(super) fn prompt(reply: Reply) {
        let manager = match manager() {
            Ok(manager) => manager,
            Err(error) => return reply.send(Err(error)),
        };
        let status = read(&manager);
        if status != PermissionStatus::NotDetermined {
            return reply.send(Ok(status));
        }
        let mut reply = Some(reply);
        let open = PROMPT.with_borrow_mut(|prompt| {
            let prompt = prompt.as_mut()?;
            prompt.replies.retain(|reply| !reply.is_abandoned());
            prompt.replies.extend(reply.take());
            Some(prompt.manager.clone())
        });
        if let Some(manager) = open {
            // The system drops a request that it cannot show, such as one from
            // the background, without a word. It ignores this one while the
            // prompt is up.
            // SAFETY: a plain call on the main thread.
            unsafe { manager.requestWhenInUseAuthorization() };
            return;
        }
        // SAFETY: a plain `NSObject` subclass without ivars.
        let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
        PROMPT.set(Some(Prompt {
            manager: manager.clone(),
            _delegate: delegate.clone(),
            replies: reply.into_iter().collect(),
        }));
        // SAFETY: `PROMPT` keeps the delegate for as long as the manager.
        unsafe {
            manager.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            manager.requestWhenInUseAuthorization();
        }
    }
}

/// The first `CBCentralManager` of an app opens the prompt.
#[cfg(feature = "permission-bluetooth")]
mod bluetooth {
    use super::{DENIED, PermissionStatus, Reply};
    use objc2::{
        AnyThread, define_class, msg_send,
        rc::Retained,
        runtime::{NSObject, NSObjectProtocol, ProtocolObject},
    };
    use objc2_core_bluetooth::{
        CBCentralManager, CBCentralManagerDelegate, CBManager, CBManagerAuthorization,
    };
    use std::cell::RefCell;

    /// The manager must live as long as its prompt, and holds its delegate
    /// weakly.
    struct Prompt {
        _manager: Retained<CBCentralManager>,
        _delegate: Retained<Delegate>,
    }

    thread_local! {
        static PROMPT: RefCell<Option<Prompt>> = const { RefCell::new(None) };
        static REPLIES: RefCell<Vec<Reply>> = const { RefCell::new(Vec::new()) };
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "IncularBluetoothPermissionDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl CBCentralManagerDelegate for Delegate {
            /// May also come before the user answered.
            #[unsafe(method(centralManagerDidUpdateState:))]
            fn changed(&self, _manager: &CBCentralManager) {
                let status = status();
                if status != PermissionStatus::NotDetermined {
                    // Released only at the end: this call still uses both.
                    let _prompt = PROMPT.take();
                    for reply in REPLIES.take() {
                        reply.send(Ok(status));
                    }
                }
            }
        }
    );

    pub(super) fn status() -> PermissionStatus {
        // Older systems do not ask.
        if !objc2::available!(ios = 13.1, macos = 10.15) {
            return PermissionStatus::NotRequired;
        }
        // SAFETY: a plain getter, there since the versions above.
        match unsafe { CBManager::authorization_class() } {
            CBManagerAuthorization::NotDetermined => PermissionStatus::NotDetermined,
            CBManagerAuthorization::AllowedAlways => PermissionStatus::Granted,
            CBManagerAuthorization::Restricted => PermissionStatus::Restricted,
            _ => DENIED,
        }
    }

    pub(super) fn prompt(reply: Reply) {
        let status = status();
        if status != PermissionStatus::NotDetermined {
            return reply.send(Ok(status));
        }
        REPLIES.with_borrow_mut(|replies| replies.push(reply));
        if PROMPT.with_borrow(Option::is_some) {
            return;
        }
        // SAFETY: a plain `NSObject` subclass without ivars.
        let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
        // SAFETY: `PROMPT` keeps the delegate for as long as the manager.
        // Without a queue the calls come on the main thread.
        let manager = unsafe {
            CBCentralManager::initWithDelegate_queue(
                CBCentralManager::alloc(),
                Some(ProtocolObject::from_ref(&*delegate)),
                None,
            )
        };
        PROMPT.set(Some(Prompt {
            _manager: manager,
            _delegate: delegate,
        }));
    }
}

#[cfg(feature = "permission-notifications")]
mod notifications {
    use super::{DENIED, OnceReply, PermissionStatus, Reply};
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::NSError;
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNAuthorizationStatus, UNNotificationSettings,
        UNUserNotificationCenter,
    };
    use std::{cell::Cell, ptr::NonNull};

    /// Replies from a thread of the notification center.
    pub(super) fn status(reply: Reply) {
        let reply = OnceReply::new(reply);
        let read = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
            // SAFETY: the center passes live settings.
            let status = unsafe { settings.as_ref() }.authorizationStatus();
            reply.send(match status {
                UNAuthorizationStatus::NotDetermined => PermissionStatus::NotDetermined,
                UNAuthorizationStatus::Authorized => PermissionStatus::Granted,
                UNAuthorizationStatus::Denied => DENIED,
                // Quiet notifications, and those of an app clip.
                _ => PermissionStatus::Limited,
            });
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .getNotificationSettingsWithCompletionHandler(&read);
    }

    /// The system answers at once when the user already has.
    pub(super) fn prompt(reply: Reply) {
        let reply = Cell::new(Some(reply));
        let answered = RcBlock::new(move |_: Bool, _: *mut NSError| {
            if let Some(reply) = reply.take() {
                status(reply);
            }
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert
                    | UNAuthorizationOptions::Badge
                    | UNAuthorizationOptions::Sound,
                &answered,
            );
    }
}
