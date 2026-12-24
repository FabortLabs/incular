//! Stable, logical application-environment values.
//!
//! These types deliberately contain no window handles or native event-loop
//! details. `incular-runtime` owns their current value and invalidation; native
//! adapters only normalize platform data into this snapshot.

use std::hash::{Hash, Hasher};

use crate::{ApplicationDefaults, EdgeInsets, LocaleResolver, TextDirection};
use icu_locale::Locale;
pub use incular_core::DeviceGestureSettings;
use incular_core::{Rect, Size};

/// The platform colour preference known to the application.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Brightness {
    #[default]
    Light,
    Dark,
}

/// Flutter's `TargetPlatform`: the platform whose conventions adaptive
/// widgets follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TargetPlatform {
    Android,
    Fuchsia,
    Ios,
    Linux,
    MacOs,
    Windows,
}

#[cfg(debug_assertions)]
thread_local! {
    static DEFAULT_PLATFORM_OVERRIDE: std::cell::Cell<Option<TargetPlatform>> =
        const { std::cell::Cell::new(None) };
}

impl TargetPlatform {
    /// The OS this build targets, with Android as the fallback for unknown
    /// targets. For adaptive UI in a browser use [`Self::current`].
    #[must_use]
    pub const fn host() -> Self {
        if cfg!(target_os = "ios") {
            Self::Ios
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else if cfg!(target_os = "fuchsia") {
            Self::Fuchsia
        } else {
            Self::Android
        }
    }

    /// Flutter's `defaultTargetPlatform`: native OS conventions, or the
    /// browser's reported OS when running on the web.
    #[must_use]
    pub fn current() -> Self {
        #[cfg(debug_assertions)]
        if let Some(platform) = Self::debug_default_override() {
            return platform;
        }
        #[cfg(target_arch = "wasm32")]
        {
            thread_local! {
                static PLATFORM: std::cell::LazyCell<TargetPlatform> =
                    std::cell::LazyCell::new(read_browser_target_platform);
            }
            PLATFORM.with(|platform| **platform)
        }
        #[cfg(not(target_arch = "wasm32"))]
        Self::host()
    }

    /// Every platform, in Flutter's order.
    pub const VALUES: [Self; 6] = [
        Self::Android,
        Self::Fuchsia,
        Self::Ios,
        Self::Linux,
        Self::MacOs,
        Self::Windows,
    ];

    /// Flutter's name for this platform, such as `iOS`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Android => "android",
            Self::Fuchsia => "fuchsia",
            Self::Ios => "iOS",
            Self::Linux => "linux",
            Self::MacOs => "macOS",
            Self::Windows => "windows",
        }
    }

    /// The platform with exactly this [`Self::name`].
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::VALUES
            .into_iter()
            .find(|platform| platform.name() == name)
    }

    /// Flutter's `debugDefaultTargetPlatformOverride` on this UI thread.
    /// Always `None` in a release build.
    #[must_use]
    pub fn debug_default_override() -> Option<Self> {
        #[cfg(debug_assertions)]
        return DEFAULT_PLATFORM_OVERRIDE.get();
        #[cfg(not(debug_assertions))]
        None
    }

    /// Makes [`Self::current`] report another platform on this UI thread,
    /// or the real one again with `None`. Mounted widgets see the change
    /// when they next build. Release builds ignore it.
    pub fn set_debug_default_override(platform: Option<Self>) {
        #[cfg(debug_assertions)]
        DEFAULT_PLATFORM_OVERRIDE.set(platform);
        #[cfg(not(debug_assertions))]
        let _ = platform;
    }

    /// Whether this is macOS or iOS.
    #[must_use]
    pub const fn is_apple(self) -> bool {
        matches!(self, Self::Ios | Self::MacOs)
    }

    /// Whether this is a desktop platform (Linux, macOS or Windows).
    #[must_use]
    pub const fn is_desktop(self) -> bool {
        matches!(self, Self::Linux | Self::MacOs | Self::Windows)
    }
}

impl Default for TargetPlatform {
    fn default() -> Self {
        Self::current()
    }
}

impl TargetPlatform {
    /// The platform a browser reports, as the Flutter web engine detects
    /// it from `navigator.platform`, `navigator.userAgent` and
    /// `navigator.maxTouchPoints`. iOS and Android win over the desktop
    /// families they can masquerade as, and unrecognized browsers fall
    /// back to Android.
    #[must_use]
    pub fn from_browser(platform: &str, user_agent: &str, max_touch_points: u32) -> Self {
        // iPadOS can ask for the desktop site and report a Mac. Android can
        // report a Linux platform; in that case Flutter consults its user agent.
        if platform.starts_with("Mac") {
            if max_touch_points > 2 {
                return Self::Ios;
            }
            return Self::MacOs;
        }
        let lower = platform.to_ascii_lowercase();
        if ["iphone", "ipad", "ipod"]
            .iter()
            .any(|name| lower.contains(name))
        {
            Self::Ios
        } else if user_agent.contains("Android") {
            Self::Android
        } else if platform.starts_with("Linux") {
            Self::Linux
        } else if platform.starts_with("Win") {
            Self::Windows
        } else {
            Self::Android
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn read_browser_target_platform() -> TargetPlatform {
    use wasm_bindgen::JsValue;

    let get = |target: &JsValue, property: &str| {
        js_sys::Reflect::get(target, &JsValue::from_str(property)).unwrap_or(JsValue::UNDEFINED)
    };
    let navigator = get(js_sys::global().as_ref(), "navigator");
    TargetPlatform::from_browser(
        &get(&navigator, "platform").as_string().unwrap_or_default(),
        &get(&navigator, "userAgent").as_string().unwrap_or_default(),
        get(&navigator, "maxTouchPoints")
            .as_f64()
            .unwrap_or_default() as u32,
    )
}

/// Flutter's `NavigationMode`: how a user moves between controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NavigationMode {
    /// Pointer or touch selects any control, and disabled controls are
    /// skipped by directional navigation.
    #[default]
    Traditional,
    /// Directional (D-pad, remote) navigation; disabled controls stay
    /// focusable so the user can learn about them.
    Directional,
}

/// The normalized sensitivity requested for a window's captured content.
///
/// The values intentionally mirror Flutter's `ContentSensitivity` policy:
/// `Sensitive` has the highest priority, followed by `AutoSensitive`, then
/// `NotSensitive`.  Platform crates consume this value without needing to
/// know anything about widget identity or the retained tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ContentSensitivity {
    #[default]
    NotSensitive,
    AutoSensitive,
    Sensitive,
}

impl ContentSensitivity {
    /// Returns the more protective of two requested sensitivities.
    #[must_use]
    pub const fn max(self, other: Self) -> Self {
        if self as u8 >= other as u8 {
            self
        } else {
            other
        }
    }
}

/// Stable pointer/input capabilities reported by a platform adapter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct InputCapabilities {
    pub mouse: bool,
    pub touch: bool,
    pub keyboard: bool,
    pub stylus: bool,
    /// A trackpad has produced a native device/gesture event in this process or
    /// was reported by an authoritative platform capability query.
    pub trackpad: bool,
}

/// Flutter's `DisplayFeatureType`: what a [`DisplayFeature`] is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DisplayFeatureType {
    #[default]
    Unknown,
    /// A seamless fold in a flexible display.
    Fold,
    /// A physical separation between two display panels.
    Hinge,
    /// A non-functional area such as a camera notch.
    Cutout,
}

/// Flutter's `DisplayFeatureState`: the posture of a fold or hinge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DisplayFeatureState {
    #[default]
    Unknown,
    /// The device is flat.
    PostureFlat,
    /// The device is partly folded, like a book or a laptop.
    PostureHalfOpened,
}

/// Flutter's `DisplayFeature`: an area of the view, in logical pixels, that
/// content should avoid, such as a hinge between two screens. A fold
/// reported with zero width still separates content while half opened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayFeature {
    pub bounds: Rect,
    pub kind: DisplayFeatureType,
    pub state: DisplayFeatureState,
}

/// Optional hardware display corner radii in logical pixels. Each size
/// describes the horizontal and vertical radius of a corner ellipse;
/// this is view metadata and does not itself clip or paint the UI.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DisplayCornerRadii {
    pub top_left: Size,
    pub top_right: Size,
    pub bottom_left: Size,
    pub bottom_right: Size,
}

impl DisplayCornerRadii {
    /// Uses the same radius on every corner.
    #[must_use]
    pub const fn all(radius: Size) -> Self {
        Self {
            top_left: radius,
            top_right: radius,
            bottom_left: radius,
            bottom_right: radius,
        }
    }
}

/// A normalized, logical window/application environment snapshot.
///
/// Insets and viewport dimensions are logical pixels. Physical dimensions are
/// retained only for resource/cache decisions; layout must use `viewport`.
#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeEnvironment {
    pub viewport: Size,
    pub physical_width: u32,
    pub physical_height: u32,
    pub scale_factor: f64,
    pub brightness: Brightness,
    pub text_scale: f32,
    /// Currently usable display margin: system obstructions (notch, status
    /// bar, home indicator) minus whatever is presently covered.
    ///
    /// The shell reduces these edges while transient UI covers them, so a
    /// shown keyboard drives an obscured bottom edge toward zero. Widgets
    /// must read the current snapshot on every layout; nothing here is
    /// reconstructed from history.
    pub safe_insets: EdgeInsets,
    /// Persistent system-obstruction margin, independent of transient
    /// occlusion. Unlike [`Self::safe_insets`], the shell never reduces
    /// these edges while the keyboard or another transient surface covers
    /// them; they are the floor `SafeArea` keeps with
    /// `maintain_bottom_view_padding`.
    pub view_padding: EdgeInsets,
    /// Currently obscured area, such as the keyboard: transient occlusion
    /// the shell reports while it covers content. Keyboard avoidance (for
    /// example the material Scaffold pad) consumes these edges directly;
    /// they are never a substitute for [`Self::view_padding`].
    pub view_insets: EdgeInsets,
    /// Ordered locale preferences parsed and canonicalized by ICU4X.
    pub locales: Vec<Locale>,
    pub text_direction: TextDirection,
    pub reduced_motion: bool,
    /// An independent disable-animations preference. Unspecified hosts
    /// that report only one motion preference retain the old fallback.
    pub disable_animations: Option<bool>,
    /// Native high-contrast/accessibility preference. This is intentionally
    /// independent of [`Brightness`]; platforms that cannot observe it leave
    /// the documented default (`false`) rather than inferring it from theme.
    pub high_contrast: bool,
    /// Areas along the edges where the system consumes gestures, such as
    /// Android's back gesture (Flutter's `systemGestureInsets`).
    pub system_gesture_insets: EdgeInsets,
    /// Areas of the view that content should avoid, such as hinges and
    /// folds (Flutter's `displayFeatures`). Native adapters that cannot
    /// observe them leave this empty.
    pub display_features: Vec<DisplayFeature>,
    /// Hardware corner radii. None indicates they are not reported.
    pub display_corner_radii: Option<DisplayCornerRadii>,
    /// Whether times use the 24-hour clock regardless of locale.
    pub always_use_24_hour_format: bool,
    /// Whether a screen reader or similar service is driving the interface.
    pub accessible_navigation: bool,
    /// Whether the platform inverts colours; images should be inverted back.
    pub invert_colors: bool,
    /// Whether switches show on/off labels (iOS).
    pub on_off_switch_labels: bool,
    /// Whether the platform asks for bold text.
    pub bold_text: bool,
    /// Whether the platform supports `SemanticsService.announce`.
    pub supports_announce: bool,
    pub navigation_mode: NavigationMode,
    /// Whether the platform can show its own text-editing context menu.
    pub supports_showing_system_context_menu: bool,
    /// Accessibility overrides of text spacing (Flutter's
    /// `lineHeightScaleFactorOverride`, `letterSpacingOverride`,
    /// `wordSpacingOverride` and `paragraphSpacingOverride`); `None` leaves
    /// the text style's value.
    pub line_height_scale_factor_override: Option<f32>,
    pub letter_spacing_override: Option<f32>,
    pub word_spacing_override: Option<f32>,
    pub paragraph_spacing_override: Option<f32>,
    pub input: InputCapabilities,
    /// Flutter's `MediaQueryData.gestureSettings`: the platform's gesture
    /// tolerances in logical pixels. Desktop and web hosts report none, as
    /// Flutter's embedders do, so recognizers keep `kTouchSlop`.
    pub gesture_settings: DeviceGestureSettings,
    /// Native activation for this window. Logical widget focus is retained by
    /// the runtime separately, so an unfocused window can resume its prior
    /// text-field focus when activated again.
    pub window_focused: bool,
    /// Whether the native compositor reports this window as fully occluded.
    /// Minimized-state scheduling is handled by the window adapter separately;
    /// this flag represents only an actual occlusion signal.
    pub window_occluded: bool,
}

impl Default for RuntimeEnvironment {
    fn default() -> Self {
        let defaults = ApplicationDefaults::DEFAULT;
        Self {
            viewport: Size::ZERO,
            physical_width: 0,
            physical_height: 0,
            scale_factor: defaults.scale_factor,
            brightness: defaults.brightness,
            text_scale: defaults.text_scale,
            safe_insets: EdgeInsets::ZERO,
            view_padding: EdgeInsets::ZERO,
            view_insets: EdgeInsets::ZERO,
            locales: Vec::new(),
            text_direction: defaults.text_direction,
            reduced_motion: defaults.reduced_motion,
            disable_animations: None,
            high_contrast: false,
            system_gesture_insets: EdgeInsets::ZERO,
            display_features: Vec::new(),
            display_corner_radii: None,
            always_use_24_hour_format: false,
            accessible_navigation: false,
            invert_colors: false,
            on_off_switch_labels: false,
            bold_text: false,
            supports_announce: false,
            navigation_mode: NavigationMode::Traditional,
            supports_showing_system_context_menu: false,
            line_height_scale_factor_override: None,
            letter_spacing_override: None,
            word_spacing_override: None,
            paragraph_spacing_override: None,
            input: InputCapabilities::default(),
            gesture_settings: DeviceGestureSettings::default(),
            window_focused: false,
            window_occluded: false,
        }
    }
}

impl Hash for RuntimeEnvironment {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Environment equality is value equality. In particular, the two
        // signs of zero must hash alike whether on their own or in geometry.
        let Self {
            viewport,
            physical_width,
            physical_height,
            scale_factor,
            brightness,
            text_scale,
            safe_insets,
            view_padding,
            view_insets,
            locales,
            text_direction,
            reduced_motion,
            disable_animations,
            high_contrast,
            system_gesture_insets,
            display_features,
            display_corner_radii,
            always_use_24_hour_format,
            accessible_navigation,
            invert_colors,
            on_off_switch_labels,
            bold_text,
            supports_announce,
            navigation_mode,
            supports_showing_system_context_menu,
            line_height_scale_factor_override,
            letter_spacing_override,
            word_spacing_override,
            paragraph_spacing_override,
            input,
            gesture_settings,
            window_focused,
            window_occluded,
        } = self;

        let f32_bits = |value: f32| if value == 0. { 0 } else { value.to_bits() };
        let size_bits = |value: Size| [value.width, value.height].map(f32_bits);
        let inset_bits =
            |value: EdgeInsets| [value.left, value.top, value.right, value.bottom].map(f32_bits);
        size_bits(*viewport).hash(state);
        physical_width.hash(state);
        physical_height.hash(state);
        let scale_bits = if *scale_factor == 0. {
            0
        } else {
            scale_factor.to_bits()
        };
        scale_bits.hash(state);
        brightness.hash(state);
        f32_bits(*text_scale).hash(state);
        for insets in [
            safe_insets,
            view_padding,
            view_insets,
            system_gesture_insets,
        ] {
            inset_bits(*insets).hash(state);
        }
        locales.hash(state);
        text_direction.hash(state);
        reduced_motion.hash(state);
        disable_animations.hash(state);
        high_contrast.hash(state);
        display_features.len().hash(state);
        for feature in display_features {
            [feature.bounds.origin.x, feature.bounds.origin.y]
                .map(f32_bits)
                .hash(state);
            size_bits(feature.bounds.size).hash(state);
            feature.kind.hash(state);
            feature.state.hash(state);
        }
        display_corner_radii
            .map(|radii| {
                [
                    radii.top_left,
                    radii.top_right,
                    radii.bottom_left,
                    radii.bottom_right,
                ]
                .map(size_bits)
            })
            .hash(state);
        always_use_24_hour_format.hash(state);
        accessible_navigation.hash(state);
        invert_colors.hash(state);
        on_off_switch_labels.hash(state);
        bold_text.hash(state);
        supports_announce.hash(state);
        navigation_mode.hash(state);
        supports_showing_system_context_menu.hash(state);
        for spacing in [
            line_height_scale_factor_override,
            letter_spacing_override,
            word_spacing_override,
            paragraph_spacing_override,
        ] {
            spacing.map(f32_bits).hash(state);
        }
        input.hash(state);
        gesture_settings.hash(state);
        window_focused.hash(state);
        window_occluded.hash(state);
    }
}

/// Physical edges selected for an inherited media inset adjustment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaQueryEdges {
    pub left: bool,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
}

impl MediaQueryEdges {
    pub const NONE: Self = Self {
        left: false,
        top: false,
        right: false,
        bottom: false,
    };
    pub const ALL: Self = Self {
        left: true,
        top: true,
        right: true,
        bottom: true,
    };

    fn replace(self, original: EdgeInsets, replacement: EdgeInsets) -> EdgeInsets {
        EdgeInsets::only(
            if self.left {
                replacement.left
            } else {
                original.left
            },
            if self.top {
                replacement.top
            } else {
                original.top
            },
            if self.right {
                replacement.right
            } else {
                original.right
            },
            if self.bottom {
                replacement.bottom
            } else {
                original.bottom
            },
        )
    }
}

impl RuntimeEnvironment {
    /// Effective Flutter disableAnimations value for this snapshot.
    #[must_use]
    pub const fn animations_disabled(&self) -> bool {
        match self.disable_animations {
            Some(disabled) => disabled,
            None => self.reduced_motion,
        }
    }

    /// Replaces or clears this view's corner metadata, leaving every other
    /// media field unchanged (Flutter's applyDisplayCornerRadii).
    #[must_use]
    pub fn apply_display_corner_radii(&self, radii: Option<DisplayCornerRadii>) -> Self {
        Self {
            display_corner_radii: radii,
            ..self.clone()
        }
    }

    /// Removes padding on the selected sides and subtracts the removed
    /// values from the corresponding persistent view padding.
    #[must_use]
    pub fn remove_padding(mut self, edges: MediaQueryEdges) -> Self {
        self.view_padding = edges.replace(
            self.view_padding,
            (self.view_padding - self.safe_insets).normalized(),
        );
        self.safe_insets = edges.replace(self.safe_insets, EdgeInsets::ZERO);
        self
    }

    /// Removes transient view insets and subtracts the amount from the
    /// corresponding view padding. The current safe padding is unchanged.
    #[must_use]
    pub fn remove_view_insets(mut self, edges: MediaQueryEdges) -> Self {
        self.view_padding = edges.replace(
            self.view_padding,
            (self.view_padding - self.view_insets).normalized(),
        );
        self.view_insets = edges.replace(self.view_insets, EdgeInsets::ZERO);
        self
    }

    /// Clears both safe padding and persistent view padding only on the
    /// selected sides. Transient insets are unchanged.
    #[must_use]
    pub fn remove_view_padding(mut self, edges: MediaQueryEdges) -> Self {
        self.safe_insets = edges.replace(self.safe_insets, EdgeInsets::ZERO);
        self.view_padding = edges.replace(self.view_padding, EdgeInsets::ZERO);
        self
    }

    /// Keeps display features overlapping a sub-screen and subtracts the
    /// space outside that sub-screen from safe padding, persistent padding,
    /// and transient view insets. Reported view size remains unchanged.
    #[must_use]
    pub fn remove_display_features(mut self, sub_screen: Rect) -> Self {
        let left = sub_screen.origin.x;
        let top = sub_screen.origin.y;
        let right = self.viewport.width - (left + sub_screen.size.width);
        let bottom = self.viewport.height - (top + sub_screen.size.height);
        debug_assert!(
            left >= 0. && top >= 0. && right >= 0. && bottom >= 0.,
            "sub-screen must be within the view"
        );
        let outside = EdgeInsets::only(left, top, right, bottom);
        if outside.is_zero() {
            return self;
        }
        self.safe_insets = (self.safe_insets - outside).normalized();
        self.view_padding = (self.view_padding - outside).normalized();
        self.view_insets = (self.view_insets - outside).normalized();
        self.display_features
            .retain(|feature| sub_screen.intersects(feature.bounds));
        self
    }

    /// Normalizes externally supplied values without inventing platform policy.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.scale_factor = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
            self.scale_factor
        } else {
            1.0
        };
        self.text_scale = if self.text_scale.is_finite() && self.text_scale > 0.0 {
            self.text_scale
        } else {
            1.0
        };
        self.safe_insets = self.safe_insets.normalized();
        self.view_padding = self.view_padding.normalized();
        self.view_insets = self.view_insets.normalized();
        self.system_gesture_insets = self.system_gesture_insets.normalized();
        if let Some(locale) = self.primary_locale() {
            self.text_direction = LocaleResolver::text_direction(locale);
        }
        self
    }

    #[must_use]
    pub fn primary_locale(&self) -> Option<&Locale> {
        self.locales.first()
    }

    /// Resolves application-supported locales from the platform's ordered
    /// preferences using ICU4X parent-locale fallback.
    #[must_use]
    pub fn resolve_locale(&self, supported: &[Locale]) -> Option<Locale> {
        LocaleResolver::resolve(&self.locales, supported)
    }
}
