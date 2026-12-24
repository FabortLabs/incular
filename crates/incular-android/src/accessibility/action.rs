//! `AccessibilityNodeInfo` constants.

use incular_accessibility::CustomSemanticsActionId;

pub const CLICK: i32 = 1 << 4;
pub const LONG_CLICK: i32 = 1 << 5;
pub const ACCESSIBILITY_FOCUS: i32 = 1 << 6;
pub const CLEAR_ACCESSIBILITY_FOCUS: i32 = 1 << 7;
pub const NEXT_AT_GRANULARITY: i32 = 1 << 8;
pub const PREVIOUS_AT_GRANULARITY: i32 = 1 << 9;
pub const SCROLL_FORWARD: i32 = 1 << 12;
pub const SCROLL_BACKWARD: i32 = 1 << 13;
pub const COPY: i32 = 1 << 14;
pub const PASTE: i32 = 1 << 15;
pub const CUT: i32 = 1 << 16;
pub const SET_SELECTION: i32 = 1 << 17;
pub const EXPAND: i32 = 1 << 18;
pub const COLLAPSE: i32 = 1 << 19;
pub const DISMISS: i32 = 1 << 20;
pub const SET_TEXT: i32 = 1 << 21;
pub const SHOW_ON_SCREEN: i32 = 0x0102_0036;

pub const BY_CHARACTER: i32 = 1;
pub const BY_WORD: i32 = 1 << 1;
pub const BY_LINE: i32 = 1 << 2;
pub const BY_PARAGRAPH: i32 = 1 << 3;
pub const BY_PAGE: i32 = 1 << 4;

/// Android reserves the lower numbers for its own actions and resources.
const FIRST_CUSTOM: i32 = 267_386_881;

/// The number Android knows a custom action by.
pub(super) fn custom(id: CustomSemanticsActionId) -> Option<i32> {
    FIRST_CUSTOM.checked_add(i32::try_from(id.0).ok()?)
}

pub(super) fn custom_id(action: i32) -> Option<CustomSemanticsActionId> {
    let id = action.checked_sub(FIRST_CUSTOM)?;
    Some(CustomSemanticsActionId(u32::try_from(id).ok()?))
}
