//! Vibrations of phones and tablets, in browsers that have them: those based
//! on Chromium.

use incular_platform::{
    CapabilitySupport,
    device::DeviceError,
    haptics::{Capabilities, Haptic, install_host},
};
use js_sys::{Array, Reflect};
use wasm_bindgen::JsValue;

pub(crate) fn install() {
    // Chromium has the call on computers too, and says there that it worked.
    let can_play = web_sys::window().is_some_and(|window| {
        let navigator = window.navigator();
        navigator.max_touch_points() > 0
            && Reflect::has(&navigator, &JsValue::from_str("vibrate")).unwrap_or(false)
    });
    install_host(
        Capabilities::new(CapabilitySupport::from_supported(can_play)),
        move |haptic, reply| {
            reply.send(if can_play {
                play(haptic)
            } else {
                Err(DeviceError::Unsupported)
            });
        },
    );
}

fn play(haptic: Haptic) -> Result<(), DeviceError> {
    let window = web_sys::window().ok_or(DeviceError::Unavailable)?;
    let pattern: Array = pattern(haptic).iter().copied().map(JsValue::from).collect();
    if window.navigator().vibrate_with_pattern(&pattern) {
        Ok(())
    } else {
        // The user has not touched the page yet.
        Err(DeviceError::NeedsUserGesture)
    }
}

/// Milliseconds on, off, on and so forth. A browser cannot set the strength, so
/// a stronger effect is a longer one.
const fn pattern(haptic: Haptic) -> &'static [u32] {
    match haptic {
        Haptic::SelectionClick => &[5],
        Haptic::LightImpact => &[10],
        Haptic::MediumImpact => &[20],
        Haptic::HeavyImpact => &[30],
        Haptic::Vibrate => &[50],
        Haptic::SuccessNotification => &[15, 80, 25],
        Haptic::WarningNotification => &[25, 100, 15],
        Haptic::ErrorNotification => &[25, 60, 25, 60, 25],
    }
}
