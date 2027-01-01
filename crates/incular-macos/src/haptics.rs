//! Effects of a Force Touch trackpad, which plays them while a finger is on it.
//! macOS does not tell whether there is one.

use incular_platform::{
    CapabilitySupport,
    device::post_to_ui_thread,
    haptics::{Capabilities, Haptic, install_host},
};
use objc2_app_kit::{
    NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime,
    NSHapticFeedbackPerformer,
};

pub(super) fn install() {
    install_host(
        Capabilities::new(CapabilitySupport::Supported),
        |haptic, reply| {
            post_to_ui_thread(move || {
                NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(
                    pattern(haptic),
                    NSHapticFeedbackPerformanceTime::Now,
                );
                reply.send(Ok(()));
            });
        },
    );
}

/// macOS has three patterns, which feel much alike.
fn pattern(haptic: Haptic) -> NSHapticFeedbackPattern {
    match haptic {
        Haptic::SelectionClick | Haptic::LightImpact => NSHapticFeedbackPattern::Alignment,
        Haptic::MediumImpact | Haptic::HeavyImpact => NSHapticFeedbackPattern::LevelChange,
        Haptic::Vibrate
        | Haptic::SuccessNotification
        | Haptic::WarningNotification
        | Haptic::ErrorNotification => NSHapticFeedbackPattern::Generic,
    }
}
