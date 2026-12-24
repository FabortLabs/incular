//! What `IncularActivity` reports in one call, and the codes it answers to.
//!
//! JNI calls are cheap but tedious to extend, so related values cross as one
//! array or one string and are read here, on every host, where tests reach.

use incular_config::{
    Brightness, DeviceGestureSettings, DisplayCornerRadii, DisplayFeature, DisplayFeatureState,
    DisplayFeatureType, EdgeInsets,
};
use incular_core::{Offset, Rect, Size};
use incular_mobile::{MobileEnvironment, MouseCursor};
use incular_platform::{DeviceOrientation, ProcessTextAction, SuggestionSpan, SystemUiMode};

/// Between the parts of one entry in a string (ASCII unit separator).
const UNIT: char = '\u{1f}';
/// Between the entries of a string (ASCII record separator).
const RECORD: char = '\u{1e}';

/// What covers or splits the view, in physical pixels: `IncularNative.nativeViewport`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewportReport {
    view_padding: [i32; 4],
    keyboard: i32,
    system_gestures: [i32; 4],
    /// Top left, top right, bottom left, bottom right; `None` before Android 12.
    corners: Option<[i32; 4]>,
    features: Vec<[i32; 6]>,
}

impl ViewportReport {
    const FIXED: usize = 13;

    /// Reads the array Kotlin builds: the bars and cutouts (left, top, right,
    /// bottom), the keyboard's height, the gesture areas, the corner radii
    /// (-1 for unknown) and six values for each fold, hinge or cutout: its
    /// edges, its kind and its state.
    #[must_use]
    pub fn from_values(values: &[i32]) -> Option<Self> {
        let (fixed, features) = values.split_at_checked(Self::FIXED)?;
        let four = |at: usize| [fixed[at], fixed[at + 1], fixed[at + 2], fixed[at + 3]];
        Some(Self {
            view_padding: four(0),
            keyboard: fixed[4],
            system_gestures: four(5),
            corners: (fixed[9] >= 0).then(|| four(9)),
            features: features
                .chunks_exact(6)
                .map(|feature| std::array::from_fn(|at| feature[at]))
                .collect(),
        })
    }

    /// Puts the report into `environment`, in logical pixels.
    pub fn apply(&self, density: f32, environment: &mut MobileEnvironment) {
        let density = density.max(f32::EPSILON);
        let logical = |value: i32| value.max(0) as f32 / density;
        let insets = |[left, top, right, bottom]: [i32; 4]| EdgeInsets {
            left: logical(left),
            top: logical(top),
            right: logical(right),
            bottom: logical(bottom),
        };
        environment.view_padding = insets(self.view_padding);
        environment.view_insets = EdgeInsets {
            bottom: logical(self.keyboard),
            ..EdgeInsets::default()
        };
        environment.system_gesture_insets = insets(self.system_gestures);
        environment.display_corner_radii = self.corners.map(|corners| {
            let [top_left, top_right, bottom_left, bottom_right] =
                corners.map(|radius| Size::new(logical(radius), logical(radius)));
            DisplayCornerRadii {
                top_left,
                top_right,
                bottom_left,
                bottom_right,
            }
        });
        environment.display_features = self
            .features
            .iter()
            .map(|&[left, top, right, bottom, kind, state]| DisplayFeature {
                bounds: Rect::from_origin_size(
                    Offset::new(left as f32 / density, top as f32 / density),
                    Size::new(
                        (right - left) as f32 / density,
                        (bottom - top) as f32 / density,
                    ),
                ),
                kind: match kind {
                    1 => DisplayFeatureType::Fold,
                    2 => DisplayFeatureType::Hinge,
                    3 => DisplayFeatureType::Cutout,
                    _ => DisplayFeatureType::Unknown,
                },
                state: match state {
                    1 => DisplayFeatureState::PostureFlat,
                    2 => DisplayFeatureState::PostureHalfOpened,
                    _ => DisplayFeatureState::Unknown,
                },
            })
            .collect();
    }
}

/// The bits of `IncularNative.nativeSettings`.
const DARK: i32 = 1;
const BOLD_TEXT: i32 = 1 << 1;
const NO_ANIMATIONS: i32 = 1 << 2;
const SHOW_PASSWORD: i32 = 1 << 3;
const USE_24_HOURS: i32 = 1 << 4;
const TOUCH_EXPLORATION: i32 = 1 << 5;
const INVERT_COLORS: i32 = 1 << 6;
const HIGH_CONTRAST: i32 = 1 << 7;

/// The user's system settings, as `IncularActivity` reads them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SettingsReport {
    pub flags: i32,
    pub text_scale: f32,
    /// How far a finger may drift before it drags, in physical pixels.
    pub touch_slop: i32,
}

impl SettingsReport {
    /// Puts the settings into `environment`.
    pub fn apply(self, density: f32, environment: &mut MobileEnvironment) {
        let is_set = |flag: i32| self.flags & flag != 0;
        environment.brightness = Some(if is_set(DARK) {
            Brightness::Dark
        } else {
            Brightness::Light
        });
        environment.text_scale = Some(self.text_scale);
        environment.bold_text = Some(is_set(BOLD_TEXT));
        environment.reduced_motion = Some(is_set(NO_ANIMATIONS));
        environment.disable_animations = Some(is_set(NO_ANIMATIONS));
        environment.briefly_show_password = is_set(SHOW_PASSWORD);
        environment.always_use_24_hour_format = is_set(USE_24_HOURS);
        environment.accessible_navigation = is_set(TOUCH_EXPLORATION);
        environment.invert_colors = is_set(INVERT_COLORS);
        environment.high_contrast = is_set(HIGH_CONTRAST);
        // TalkBack reads live regions; Android discourages announcements.
        environment.supports_announce = false;
        environment.gesture_settings =
            DeviceGestureSettings::from_physical(Some(self.touch_slop as f32), f64::from(density));
    }
}

/// Other apps' text actions, as `id UNIT label` records.
#[must_use]
pub fn process_text_actions(encoded: &str) -> Vec<ProcessTextAction> {
    encoded
        .split(RECORD)
        .filter_map(|record| {
            let (id, label) = record.split_once(UNIT)?;
            Some(ProcessTextAction {
                id: id.into(),
                label: label.into(),
            })
        })
        .collect()
}

/// The misspelled words of `text`, as `start UNIT end UNIT suggestion…`
/// records whose offsets count UTF-16 units.
#[must_use]
pub fn misspellings(text: &str, encoded: &str) -> Vec<SuggestionSpan> {
    let offset = |field: Option<&str>| {
        let utf16 = field?.parse().ok()?;
        Some(incular_mobile::text_offsets::utf8_offset(text, utf16))
    };
    encoded
        .split(RECORD)
        .filter_map(|record| {
            let mut fields = record.split(UNIT);
            let range = offset(fields.next())?..offset(fields.next())?;
            Some(SuggestionSpan {
                range,
                suggestions: fields.map(Into::into).collect(),
            })
        })
        .collect()
}

/// The `ActivityInfo.SCREEN_ORIENTATION_*` value for the allowed rotations,
/// as Flutter's `PlatformChannel.decodeOrientations`. Android has none for
/// some sets; those fall back to the first rotation asked for.
#[must_use]
pub fn requested_orientation(orientations: &[DeviceOrientation]) -> i32 {
    const LANDSCAPE: i32 = 0;
    const PORTRAIT: i32 = 1;
    const USER: i32 = 2;
    const REVERSE_LANDSCAPE: i32 = 8;
    const REVERSE_PORTRAIT: i32 = 9;
    const USER_LANDSCAPE: i32 = 11;
    const USER_PORTRAIT: i32 = 12;
    const FULL_USER: i32 = 13;
    const UNSPECIFIED: i32 = -1;
    let bit = |orientation: &DeviceOrientation| match orientation {
        DeviceOrientation::PortraitUp => 1,
        DeviceOrientation::LandscapeLeft => 2,
        DeviceOrientation::PortraitDown => 4,
        DeviceOrientation::LandscapeRight => 8,
    };
    let Some(first) = orientations.first().map(bit) else {
        return UNSPECIFIED;
    };
    match orientations.iter().map(bit).fold(0, |set, bit| set | bit) {
        1 => PORTRAIT,
        2 => LANDSCAPE,
        4 => REVERSE_PORTRAIT,
        8 => REVERSE_LANDSCAPE,
        5 => USER_PORTRAIT,
        10 => USER_LANDSCAPE,
        11 => USER,
        15 => FULL_USER,
        _ => match first {
            2 => LANDSCAPE,
            4 => REVERSE_PORTRAIT,
            8 => REVERSE_LANDSCAPE,
            _ => PORTRAIT,
        },
    }
}

/// The code `SystemBars.setMode` knows `mode` by. Manual bars are set one by
/// one instead.
#[must_use]
pub const fn system_ui_mode(mode: SystemUiMode) -> Option<i32> {
    Some(match mode {
        SystemUiMode::LeanBack => 0,
        SystemUiMode::Immersive => 1,
        SystemUiMode::ImmersiveSticky => 2,
        SystemUiMode::EdgeToEdge => 3,
        SystemUiMode::Manual => return None,
    })
}

/// The `PointerIcon.TYPE_*` value of a cursor; `None` leaves it to the system.
#[must_use]
pub const fn pointer_icon(cursor: MouseCursor) -> Option<i32> {
    Some(match cursor {
        MouseCursor::Uncontrolled => return None,
        MouseCursor::Hidden => 0,
        // Android has neither a background-busy nor a disappearing cursor.
        MouseCursor::Defer
        | MouseCursor::Basic
        | MouseCursor::Progress
        | MouseCursor::Disappearing => 1000,
        MouseCursor::ContextMenu => 1001,
        MouseCursor::Click => 1002,
        MouseCursor::Help => 1003,
        MouseCursor::Wait => 1004,
        MouseCursor::Cell => 1006,
        MouseCursor::Crosshair => 1007,
        MouseCursor::Text => 1008,
        MouseCursor::VerticalText => 1009,
        MouseCursor::Alias => 1010,
        MouseCursor::Copy => 1011,
        MouseCursor::NotAllowed | MouseCursor::NoDrop => 1012,
        MouseCursor::Move | MouseCursor::AllScroll => 1013,
        MouseCursor::ResizeHorizontal
        | MouseCursor::ResizeLeft
        | MouseCursor::ResizeRight
        | MouseCursor::ResizeColumn => 1014,
        MouseCursor::ResizeVertical
        | MouseCursor::ResizeUp
        | MouseCursor::ResizeDown
        | MouseCursor::ResizeRow => 1015,
        MouseCursor::ResizeUpRightDownLeft
        | MouseCursor::ResizeUpRight
        | MouseCursor::ResizeDownLeft => 1016,
        MouseCursor::ResizeUpLeftDownRight
        | MouseCursor::ResizeUpLeft
        | MouseCursor::ResizeDownRight => 1017,
        MouseCursor::ZoomIn => 1018,
        MouseCursor::ZoomOut => 1019,
        MouseCursor::Grab => 1020,
        MouseCursor::Grabbing => 1021,
    })
}
