# Home and End editing intents above an unfocused field

The pinned `widgets/default_text_editing_shortcuts_test.dart:910`
registration passed all six platform variants. The mounted native
fixture installs the three corresponding typed action families around
the focused ancestor of an editable field. It checks Home and End
with no modifiers, Shift, Control, and Control+Shift on every platform.

Android, Fuchsia and Windows dispatch the line-boundary intent with
soft-wrap continuation; Linux uses the same intent without
continuation. Shift extends rather than collapsing, and Control
changes the target from line to document. Apple's Shift variation
expands to a document edge; the other chords do not invoke any of the
selection intents observed by this fixture. No case changes the
unfocused field or moves focus. Existing focused-editor Home/End
selection and scrolling checks remain unchanged.
