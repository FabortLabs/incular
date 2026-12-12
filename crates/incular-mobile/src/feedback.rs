/// Explicit, ordered feedback requested by the runtime. The shell applies
/// these after releasing its mutable engine borrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileFeedback {
    Sound(incular_platform::SystemSoundType),
    Haptic(incular_platform::HapticFeedbackType),
}
