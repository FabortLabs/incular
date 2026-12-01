//! Feedback on the Activity's decor view, matching Flutter's Android host.

use incular_mobile::MobileFeedback;
use incular_platform::{HapticFeedbackType, SystemSoundType};

use super::java;

pub(super) fn apply(requests: Vec<MobileFeedback>) {
    for request in requests {
        match request {
            MobileFeedback::Sound(SystemSoundType::Click) => {
                java::call_void(c"playSystemClick", c"()V", &[]);
            }
            MobileFeedback::Sound(_) => {}
            MobileFeedback::Haptic(effect) => {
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
                java::call_void(c"performFrameworkHaptic", c"(I)V", &[java::Arg::Int(kind)]);
            }
        }
    }
}
