//! The user's system settings: dark mode, text size, languages, clock and
//! accessibility, after Flutter's `onUserSettingsChanged` and
//! `FlutterAccessibilityFeatures`.

use super::{IncularTarget, accessibility, controller, view::IncularView, with_shell};
use incular_config::{Brightness, Locale};
use incular_mobile::MobileEnvironment;
use incular_platform::canonicalize_system_locales;
use objc2::{available, sel};
use objc2_foundation::{
    MainThreadMarker, NSCurrentLocaleDidChangeNotification, NSDateFormatter, NSLocale,
    NSNotificationCenter, NSString,
};
use objc2_ui_kit::{
    UIAccessibilityBoldTextStatusDidChangeNotification, UIAccessibilityContrast,
    UIAccessibilityDarkerSystemColorsEnabled,
    UIAccessibilityDarkerSystemColorsStatusDidChangeNotification,
    UIAccessibilityInvertColorsStatusDidChangeNotification, UIAccessibilityIsBoldTextEnabled,
    UIAccessibilityIsInvertColorsEnabled, UIAccessibilityIsOnOffSwitchLabelsEnabled,
    UIAccessibilityIsReduceMotionEnabled, UIAccessibilityIsSwitchControlRunning,
    UIAccessibilityIsVoiceOverRunning, UIAccessibilityOnOffSwitchLabelsDidChangeNotification,
    UIAccessibilityReduceMotionStatusDidChangeNotification,
    UIAccessibilitySpeakScreenStatusDidChangeNotification,
    UIAccessibilitySwitchControlStatusDidChangeNotification,
    UIAccessibilityVoiceOverStatusDidChangeNotification, UIApplication, UIContentSizeCategory,
    UIContentSizeCategoryAccessibilityExtraExtraExtraLarge,
    UIContentSizeCategoryAccessibilityExtraExtraLarge,
    UIContentSizeCategoryAccessibilityExtraLarge, UIContentSizeCategoryAccessibilityLarge,
    UIContentSizeCategoryAccessibilityMedium, UIContentSizeCategoryDidChangeNotification,
    UIContentSizeCategoryExtraExtraExtraLarge, UIContentSizeCategoryExtraExtraLarge,
    UIContentSizeCategoryExtraLarge, UIContentSizeCategoryExtraSmall, UIContentSizeCategoryMedium,
    UIContentSizeCategorySmall, UITraitEnvironment, UIUserInterfaceStyle,
};

pub(super) fn observe(target: &IncularTarget) {
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: the target is never released and `settingsChanged:` takes the
    // notification; the names are constants the frameworks define.
    unsafe {
        for name in [
            UIContentSizeCategoryDidChangeNotification,
            UIAccessibilityVoiceOverStatusDidChangeNotification,
            UIAccessibilitySwitchControlStatusDidChangeNotification,
            UIAccessibilitySpeakScreenStatusDidChangeNotification,
            UIAccessibilityInvertColorsStatusDidChangeNotification,
            UIAccessibilityReduceMotionStatusDidChangeNotification,
            UIAccessibilityBoldTextStatusDidChangeNotification,
            UIAccessibilityDarkerSystemColorsStatusDidChangeNotification,
            UIAccessibilityOnOffSwitchLabelsDidChangeNotification,
            NSCurrentLocaleDidChangeNotification,
        ] {
            center.addObserver_selector_name_object(
                target,
                sel!(settingsChanged:),
                Some(name),
                None,
            );
        }
    }
}

/// Reads the settings again and reports what changed.
pub(super) fn refresh() {
    let Some(view) = controller().and_then(|controller| controller.incular_view()) else {
        return;
    };
    let read = settings(&view);
    with_shell(|shell| shell.update_environment(read));
    accessibility::refresh();
}

/// What the settings say now. UIKit is asked before the engine is borrowed.
fn settings(view: &IncularView) -> impl FnOnce(&mut MobileEnvironment) + use<> {
    let traits = view.traitCollection();
    // SAFETY: plain property reads.
    let (style, contrast) =
        unsafe { (traits.userInterfaceStyle(), traits.accessibilityContrast()) };
    let brightness = if style == UIUserInterfaceStyle::Dark {
        Brightness::Dark
    } else {
        Brightness::Light
    };
    let high_contrast =
        contrast == UIAccessibilityContrast::High || UIAccessibilityDarkerSystemColorsEnabled();
    let mtm = MainThreadMarker::from(view);
    let text_scale =
        text_scale(&UIApplication::sharedApplication(mtm).preferredContentSizeCategory());
    let locales = preferred_locales();
    let accessible_navigation =
        UIAccessibilityIsVoiceOverRunning() || UIAccessibilityIsSwitchControlRunning();
    let reduced_motion = UIAccessibilityIsReduceMotionEnabled();
    let bold_text = UIAccessibilityIsBoldTextEnabled();
    let invert_colors = UIAccessibilityIsInvertColorsEnabled();
    let on_off_switch_labels = UIAccessibilityIsOnOffSwitchLabelsEnabled();
    let always_use_24_hour_format = uses_24_hour_clock();
    let system_context_menu = available!(ios = 16.0);
    move |environment| {
        environment.brightness = Some(brightness);
        environment.high_contrast = high_contrast;
        environment.text_scale = Some(text_scale);
        environment.locales = (!locales.is_empty()).then_some(locales);
        environment.accessible_navigation = accessible_navigation;
        environment.reduced_motion = Some(reduced_motion);
        // Reduced motion alone does not turn animations off.
        environment.disable_animations = Some(false);
        environment.bold_text = Some(bold_text);
        environment.invert_colors = invert_colors;
        environment.on_off_switch_labels = on_off_switch_labels;
        environment.always_use_24_hour_format = always_use_24_hour_format;
        environment.supports_announce = true;
        environment.supports_showing_system_context_menu = system_context_menu;
    }
}

/// The user's languages, the first one first.
pub(super) fn preferred_locales() -> Vec<Locale> {
    let languages: Vec<String> = NSLocale::preferredLanguages()
        .iter()
        .map(|language| language.to_string())
        .collect();
    canonicalize_system_locales(&languages)
}

/// The body text size of each setting, relative to the default of 17 points.
fn text_scale(category: &UIContentSizeCategory) -> f32 {
    const DEFAULT: f32 = 17.0;
    // SAFETY: constants UIKit defines.
    let sizes = unsafe {
        [
            (UIContentSizeCategoryExtraSmall, 14.0),
            (UIContentSizeCategorySmall, 15.0),
            (UIContentSizeCategoryMedium, 16.0),
            (UIContentSizeCategoryExtraLarge, 19.0),
            (UIContentSizeCategoryExtraExtraLarge, 21.0),
            (UIContentSizeCategoryExtraExtraExtraLarge, 23.0),
            (UIContentSizeCategoryAccessibilityMedium, 28.0),
            (UIContentSizeCategoryAccessibilityLarge, 33.0),
            (UIContentSizeCategoryAccessibilityExtraLarge, 40.0),
            (UIContentSizeCategoryAccessibilityExtraExtraLarge, 47.0),
            (UIContentSizeCategoryAccessibilityExtraExtraExtraLarge, 53.0),
        ]
    };
    sizes
        .iter()
        .find(|(name, _)| *name == category)
        .map_or(1.0, |(_, size)| size / DEFAULT)
}

/// Whether the clock shows no "AM" or "PM" in the user's own format.
fn uses_24_hour_clock() -> bool {
    NSDateFormatter::dateFormatFromTemplate_options_locale(
        &NSString::from_str("j"),
        0,
        Some(&NSLocale::currentLocale()),
    )
    .is_some_and(|format| !format.to_string().contains('a'))
}
