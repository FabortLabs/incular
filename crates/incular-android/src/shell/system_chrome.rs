//! The phone's interface around the app: system bars, rotation, the recents
//! screen, protected content and the mouse cursor, following Flutter's
//! `PlatformPlugin`. Kotlin applies all of it in `SystemBars`.
//!
//! Icon brightness crosses as `-1` (unset), `0` (light icons) or `1` (dark
//! icons). Colours cross as ARGB; `flags` says which colours are set.

use super::java::{self, Arg};
use crate::activity_reports::{pointer_icon, requested_orientation, system_ui_mode};
use incular_config::{Brightness, ContentSensitivity};
use incular_core::Color;
use incular_mobile::{MouseCursor, SystemChromeCommand};
use incular_platform::{SystemUiOverlay, SystemUiOverlayStyle};
use jni_sys::jint;

const ICON_UNSET: jint = -1;
const ICON_LIGHT: jint = 0;
const ICON_DARK: jint = 1;
/// `flags` bit: `statusColor` is set.
const FLAG_STATUS_COLOR: jint = 1;
/// `flags` bit: `navColor` is set.
const FLAG_NAVIGATION_COLOR: jint = 2;

/// Makes one change to the system interface.
pub(super) fn apply(command: SystemChromeCommand) {
    match command {
        SystemChromeCommand::PreferredOrientations(orientations) => java::call_void(
            c"setRequestedOrientation",
            c"(I)V",
            &[Arg::Int(requested_orientation(&orientations))],
        ),
        SystemChromeCommand::UiMode(mode) => {
            if let Some(mode) = system_ui_mode(mode) {
                java::call_void(c"setSystemUiMode", c"(I)V", &[Arg::Int(mode)]);
            }
        }
        SystemChromeCommand::UiOverlays(overlays) => java::call_void(
            c"setSystemUiOverlays",
            c"(ZZ)V",
            &[
                Arg::Bool(overlays.contains(&SystemUiOverlay::Top)),
                Arg::Bool(overlays.contains(&SystemUiOverlay::Bottom)),
            ],
        ),
        SystemChromeCommand::RestoreUiOverlays => {
            java::call_void(c"restoreSystemUi", c"()V", &[]);
        }
        SystemChromeCommand::SwitcherDescription(description) => java::call_void(
            c"setTaskDescription",
            c"(Ljava/lang/String;I)V",
            &[
                Arg::OptionalStr(description.label.as_deref()),
                Arg::Int(description.primary_color.unwrap_or(0).cast_signed()),
            ],
        ),
        SystemChromeCommand::ContentSensitivity(sensitivity) => java::call_void(
            c"setContentSensitivity",
            c"(I)V",
            &[Arg::Int(match sensitivity {
                ContentSensitivity::AutoSensitive => 0,
                ContentSensitivity::Sensitive => 1,
                ContentSensitivity::NotSensitive => 2,
            })],
        ),
    }
}

/// What the view and its window have now; `None` without an activity.
pub(super) fn content_sensitivity() -> Option<ContentSensitivity> {
    match java::call_int(c"contentSensitivity", c"()I", &[])? {
        0 => Some(ContentSensitivity::AutoSensitive),
        1 => Some(ContentSensitivity::Sensitive),
        2 => Some(ContentSensitivity::NotSensitive),
        _ => None,
    }
}

pub(super) fn show_cursor(cursor: MouseCursor) {
    if let Some(icon) = pointer_icon(cursor) {
        java::call_void(c"setPointerIcon", c"(I)V", &[Arg::Int(icon)]);
    }
}

/// Applies the style's status and navigation bar fields on the Kotlin side.
pub(super) fn apply_style(style: SystemUiOverlayStyle) {
    let mut flags = 0;
    let status_color = style.status_bar_color.map_or(0, |color| {
        flags |= FLAG_STATUS_COLOR;
        argb(color)
    });
    let navigation_color = style.system_navigation_bar_color.map_or(0, |color| {
        flags |= FLAG_NAVIGATION_COLOR;
        argb(color)
    });
    java::call_void(
        c"setSystemUiOverlayStyle",
        c"(IIIII)V",
        &[
            Arg::Int(icons(style.status_bar_icon_brightness)),
            Arg::Int(icons(style.system_navigation_bar_icon_brightness)),
            Arg::Int(status_color),
            Arg::Int(navigation_color),
            Arg::Int(flags),
        ],
    );
}

/// Flutter's icon brightness: `Brightness::Dark` draws dark icons.
fn icons(brightness: Option<Brightness>) -> jint {
    match brightness {
        None => ICON_UNSET,
        Some(Brightness::Light) => ICON_LIGHT,
        Some(Brightness::Dark) => ICON_DARK,
    }
}

/// `android.graphics.Color` ARGB as a Java `int`.
fn argb(color: Color) -> jint {
    jint::from_be_bytes([color.alpha, color.red, color.green, color.blue])
}
