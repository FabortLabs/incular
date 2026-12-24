//! A text field a reader can edit, after Flutter's
//! `TextInputSemanticsObject`: the element passes `UITextInput` on to the
//! view that has the keyboard, or to one that only holds the text.

use super::{ask, object, text_input};
use crate::accessibility::ElementKind;
use incular_platform::TextInputState;
use objc2::{
    ProtocolType, ffi,
    rc::Retained,
    runtime::{AnyProtocol, Bool, Sel},
};
use objc2_foundation::MainThreadMarker;
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIAccessibilityTraits, UIKeyInput, UIResponderStandardEditActions,
    UITextInput, UITextInputTraits,
};
use text_input::InputView;

/// UIKit has no name for this trait, which makes VoiceOver call a field with
/// text an empty line.
const EMPTY_LINE: UIAccessibilityTraits = 0x8000_0000_0000;

pub(super) fn is_field(id: i32) -> bool {
    ask(|bridge| bridge.kind(id)) == Some(ElementKind::TextField)
}

/// The view that has the text of the field.
pub(super) fn surrogate(id: i32) -> Option<Retained<InputView>> {
    if !is_field(id) {
        return None;
    }
    if ask(|bridge| bridge.has_input_focus(id))
        && let Some(active) = text_input::active_view()
    {
        return Some(active);
    }
    let holder = object(
        id,
        |objects| &mut objects.text,
        |mtm, _| InputView::inactive(mtm),
    )?;
    let state = ask(|bridge| {
        let (text, selection) = bridge.field_text(id)?;
        let [base, extent] = selection.map(|offset| usize::try_from(offset).unwrap_or_default());
        Some(TextInputState {
            text: text.into(),
            selection_start: incular_mobile::text_offsets::utf8_offset(text, base),
            selection_end: incular_mobile::text_offsets::utf8_offset(text, extent),
            composing: None,
        })
    })?;
    holder.set_state(&state);
    Some(holder)
}

pub(super) fn traits(text: &InputView, mtm: MainThreadMarker) -> UIAccessibilityTraits {
    text.accessibilityTraits(mtm) & !EMPTY_LINE
}

pub(super) fn is_input(protocol: &AnyProtocol) -> bool {
    [
        <dyn UITextInput>::protocol(),
        <dyn UIKeyInput>::protocol(),
        <dyn UITextInputTraits>::protocol(),
    ]
    .into_iter()
    .flatten()
    .any(|input| input == protocol)
}

/// Whether the selector reads or edits a text.
pub(super) fn edits(selector: Sel) -> bool {
    [
        <dyn UITextInput>::protocol(),
        <dyn UIResponderStandardEditActions>::protocol(),
    ]
    .into_iter()
    .flatten()
    .any(|protocol| {
        [Bool::YES, Bool::NO].into_iter().any(|required| {
            // SAFETY: the protocol is alive; an unknown method has no name.
            let method = unsafe {
                ffi::protocol_getMethodDescription(protocol, selector, required, Bool::YES)
            };
            method.name.is_some()
        })
    })
}
