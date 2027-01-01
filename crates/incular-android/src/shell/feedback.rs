//! Feedback on the Activity's decor view, matching Flutter's Android host.

use incular_mobile::MobileFeedback;
use incular_platform::{
    CapabilitySupport, HapticFeedbackType, SystemSoundType,
    device::{DeviceError, post_to_ui_thread},
    haptics::{Capabilities, install_host},
};

use super::java;

pub(super) fn apply(requests: Vec<MobileFeedback>) {
    for request in requests {
        match request {
            MobileFeedback::Sound(SystemSoundType::Click) => {
                java::call_void(c"playSystemClick", c"()V", &[]);
            }
            MobileFeedback::Sound(_) => {}
            MobileFeedback::Haptic(effect) => {
                play(effect);
            }
        }
    }
}

/// Installs what answers `incular_platform::haptics`, after the app got its
/// Android context.
pub(super) fn install_haptics() {
    let has_vibrator = java::call_bool(c"hasVibrator", c"()Z", &[]);
    let support = CapabilitySupport::from_supported(has_vibrator);
    install_host(Capabilities::new(support), move |effect, reply| {
        if !has_vibrator {
            return reply.send(Err(DeviceError::Unsupported));
        }
        post_to_ui_thread(move || {
            reply.send(if play(effect) {
                Ok(())
            } else {
                Err(DeviceError::Unavailable)
            });
        });
    });
}

fn play(effect: HapticFeedbackType) -> bool {
    let kind = match effect {
        HapticFeedbackType::Vibrate => 0,
        HapticFeedbackType::LightImpact => 1,
        HapticFeedbackType::MediumImpact => 2,
        HapticFeedbackType::HeavyImpact => 3,
        HapticFeedbackType::SelectionClick => 4,
        HapticFeedbackType::SuccessNotification => 5,
        HapticFeedbackType::WarningNotification => 6,
        HapticFeedbackType::ErrorNotification => 7,
    };
    java::call_bool(c"performFrameworkHaptic", c"(I)Z", &[java::Arg::Int(kind)])
}
