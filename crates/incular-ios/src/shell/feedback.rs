//! iOS system sounds and UIKit feedback generators, called on the main thread.

use incular_mobile::MobileFeedback;
use incular_platform::{
    CapabilitySupport, HapticFeedbackType, SystemSoundType,
    device::{DeviceError, post_to_ui_thread},
    haptics::{Capabilities, install_host},
};
use objc2_foundation::MainThreadMarker;
use objc2_ui_kit::{
    UIDevice, UIImpactFeedbackGenerator, UIImpactFeedbackStyle, UINotificationFeedbackGenerator,
    UINotificationFeedbackType, UISelectionFeedbackGenerator, UIUserInterfaceIdiom,
};

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioServicesPlaySystemSound(sound: u32);
}

const SYSTEM_VIBRATE: u32 = 4095;
const KEY_PRESS_CLICK: u32 = 1306;
const PICKER_TICK: u32 = 1157;

pub(super) fn apply(request: MobileFeedback) {
    let mtm = MainThreadMarker::new().expect("iOS feedback runs on the main thread");
    match request {
        MobileFeedback::Sound(SystemSoundType::Click) => play_sound(KEY_PRESS_CLICK),
        MobileFeedback::Sound(SystemSoundType::Tick) => play_sound(PICKER_TICK),
        MobileFeedback::Sound(SystemSoundType::Alert) => {}
        MobileFeedback::Haptic(effect) => haptic(mtm, effect),
    }
}

/// Installs what answers `incular_platform::haptics`. Only iPhones have a
/// Taptic Engine; UIKit keeps silent on other devices and does not tell.
pub(super) fn install_haptics(mtm: MainThreadMarker) {
    let is_phone = UIDevice::currentDevice(mtm).userInterfaceIdiom() == UIUserInterfaceIdiom::Phone;
    let support = CapabilitySupport::from_supported(is_phone);
    install_host(Capabilities::new(support), move |effect, reply| {
        if !is_phone {
            return reply.send(Err(DeviceError::Unsupported));
        }
        post_to_ui_thread(move || {
            apply(MobileFeedback::Haptic(effect));
            reply.send(Ok(()));
        });
    });
}

fn play_sound(id: u32) {
    // SAFETY: IDs are fixed platform system sounds, not application sounds.
    unsafe { AudioServicesPlaySystemSound(id) }
}

fn haptic(mtm: MainThreadMarker, effect: HapticFeedbackType) {
    match effect {
        HapticFeedbackType::Vibrate => play_sound(SYSTEM_VIBRATE),
        HapticFeedbackType::LightImpact => impact(mtm, UIImpactFeedbackStyle::Light),
        HapticFeedbackType::MediumImpact => impact(mtm, UIImpactFeedbackStyle::Medium),
        HapticFeedbackType::HeavyImpact => impact(mtm, UIImpactFeedbackStyle::Heavy),
        HapticFeedbackType::SelectionClick => {
            UISelectionFeedbackGenerator::new(mtm).selectionChanged();
        }
        HapticFeedbackType::SuccessNotification => {
            notification(mtm, UINotificationFeedbackType::Success)
        }
        HapticFeedbackType::WarningNotification => {
            notification(mtm, UINotificationFeedbackType::Warning)
        }
        HapticFeedbackType::ErrorNotification => {
            notification(mtm, UINotificationFeedbackType::Error)
        }
    }
}

// The iOS 17.5 replacement requires a view; Flutter uses the legacy
// initializer so the same effect works on its earlier deployment targets.
#[allow(deprecated)]
fn impact(mtm: MainThreadMarker, style: UIImpactFeedbackStyle) {
    UIImpactFeedbackGenerator::initWithStyle(mtm.alloc(), style).impactOccurred();
}

fn notification(mtm: MainThreadMarker, effect: UINotificationFeedbackType) {
    UINotificationFeedbackGenerator::new(mtm).notificationOccurred(effect);
}
