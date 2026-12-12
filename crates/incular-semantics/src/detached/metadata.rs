use crate::{CheckedState, SemanticActionKind, SemanticAnnotationFlag, SemanticState};

/// Reuses the portable state in a detached diagnostic, preserving the
/// Flutter-only merge request separately from the platform projection.
#[derive(Clone, Debug)]
pub(super) struct DraftMetadata {
    pub(super) state: SemanticState,
    pub(super) actions: Vec<SemanticActionKind>,
    pub(super) merge_descendants: bool,
}

// Flutter's engine bit order is also the order seen in its debug inventory.
// Native-only logical scrolling commands come after the portable actions.
const ACTION_NAMES: &[(SemanticActionKind, &str)] = {
    use SemanticActionKind as A;
    &[
        (A::Activate, "tap"),
        (A::LongPress, "longPress"),
        (A::ScrollLeft, "scrollLeft"),
        (A::ScrollRight, "scrollRight"),
        (A::ScrollUp, "scrollUp"),
        (A::ScrollDown, "scrollDown"),
        (A::Increment, "increase"),
        (A::Decrement, "decrease"),
        (A::ShowOnScreen, "showOnScreen"),
        (
            A::MoveCursorForwardByCharacter,
            "moveCursorForwardByCharacter",
        ),
        (
            A::MoveCursorBackwardByCharacter,
            "moveCursorBackwardByCharacter",
        ),
        (A::SetSelection, "setSelection"),
        (A::Copy, "copy"),
        (A::Cut, "cut"),
        (A::Paste, "paste"),
        (A::DidGainAccessibilityFocus, "didGainAccessibilityFocus"),
        (A::DidLoseAccessibilityFocus, "didLoseAccessibilityFocus"),
        (A::Custom, "customAction"),
        (A::Dismiss, "dismiss"),
        (A::MoveCursorForwardByWord, "moveCursorForwardByWord"),
        (A::MoveCursorBackwardByWord, "moveCursorBackwardByWord"),
        (A::SetText, "setText"),
        (A::Focus, "focus"),
        (A::ScrollToOffset, "scrollToOffset"),
        (A::Expand, "expand"),
        (A::Collapse, "collapse"),
        (A::ScrollForward, "scrollForward"),
        (A::ScrollBackward, "scrollBackward"),
    ]
};

pub(super) fn actions(actions: &[SemanticActionKind]) -> impl Iterator<Item = &'static str> + '_ {
    ACTION_NAMES
        .iter()
        .filter_map(move |(kind, name)| actions.contains(kind).then_some(*name))
}

pub(super) fn flags(state: &SemanticState) -> impl Iterator<Item = &'static str> {
    use SemanticAnnotationFlag as Flag;
    let annotation = |flag| state.annotation_flags.get(flag) == Some(true);
    [
        (state.checked.is_some(), "hasCheckedState"),
        (state.checked == Some(CheckedState::Checked), "isChecked"),
        (state.selected, "isSelected"),
        (annotation(Flag::Button), "isButton"),
        (annotation(Flag::TextField), "isTextField"),
        (state.input_focus_state() == Some(true), "isFocused"),
        (state.enabled_state().is_some(), "hasEnabledState"),
        (state.enabled_state() == Some(true), "isEnabled"),
        (
            annotation(Flag::MutuallyExclusiveGroup),
            "isInMutuallyExclusiveGroup",
        ),
        (annotation(Flag::Header), "isHeader"),
        (state.obscured, "isObscured"),
        (annotation(Flag::ScopesRoute), "scopesRoute"),
        (annotation(Flag::NamesRoute), "namesRoute"),
        (state.hidden, "isHidden"),
        (annotation(Flag::Image), "isImage"),
        (state.live_region, "isLiveRegion"),
        (state.toggled.is_some(), "hasToggledState"),
        (state.toggled == Some(true), "isToggled"),
        (state.has_implicit_scrolling, "hasImplicitScrolling"),
        (state.multiline, "isMultiline"),
        (state.read_only, "isReadOnly"),
        (state.input_focus_state().is_some(), "isFocusable"),
        (annotation(Flag::Link), "isLink"),
        (annotation(Flag::Slider), "isSlider"),
        (annotation(Flag::KeyboardKey), "isKeyboardKey"),
        (
            state.checked == Some(CheckedState::Indeterminate),
            "isCheckStateMixed",
        ),
        (state.expanded.is_some(), "hasExpandedState"),
        (state.expanded == Some(true), "isExpanded"),
        (state.declared_selected().is_some(), "hasSelectedState"),
        (state.required_state().is_some(), "hasRequiredState"),
        (state.required, "isRequired"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
}
