# Tagged autofill updates in mounted editors

The authored Flutter VM control uses real EditableText widgets and the
Flutter text-input binary messenger. A sender-zero update fills the
nonfocused field in the active group, ignores the nested group, leaves
read-only text unchanged, and does not move focus. It emits one change
callback per accepted replacement. A disabled field stops accepting
its existing tag.

Incular's optional Flutter channel adapter now obtains grouped
configuration from the actual mounted runtime. It includes other
eligible fields without focusing them and routes edits to their real
editing controllers. The UTF-16 offsets around an emoji become valid
Rust byte boundaries. Reverse selection, visual affinity, and the
directional flag survive; a hidden nonfocused editor does not retain
an IME composing range, as observed on the pinned reference. An unset
selection remains unset, rather than becoming a position-zero caret.

Extra Incular controls reject an unrepresentable noncollapsed batch before
changing any controller and isolate tags by runtime as well as retained
element generation. Nothing here verifies an actual browser or device
password-manager session. This is integration evidence for the
previously paired services case, not an extra upstream registration.

## Autofill leaves focus on the original editor

The pinned `widgets/editable_text_test.dart:10531` registration passed.
The native test taps the first of two mounted neutral editors, then
sends a tagged editing value to the disconnected second editor through
the production autofill receiver. Its password value and collapsed
selection are updated without changing the active editor or focus
nodes. The first editor remains untouched. This verifies the retained
contract, not a native OS autofill UI.

## Collapsed caret between UTF-16 surrogate code units

The authored pinned Flutter VM probe
`reference-probes/test/tagged_autofill_utf16_interior_test.dart` sends
`a🦄z` to a mounted, unfocused autofill peer, with collapsed offset 2
and upstream affinity. It verifies that the raw offset and affinity
survive, and that the active field remains focused and unchanged.

The native counterpart drives the same tagged receiver, verifies the
real controller and the peer editing state advertised to the host,
and confirms that the first notification already carries offset 2.
Its UTF-8 projection is byte 1 upstream and byte 5 downstream. An
identical replay does not notify again, and an out-of-range offset
rejects the complete batch before any field is changed. When an input
formatter changes the proposed text, its result wins and the wire
caret sidecar is discarded. This supplemental case does not increment
the exact-upstream registration count.

## The next packet after a late keyed editor move

The authored pinned reference and native sender both mount two
autofill groups, acquire stable tags from each, and use a real tap
to focus an editor in the first group. A packet naming both peers
updates only that group's peer. An unchanged rebuild sends no
attachment change. The same editor moves into the other group
through a late LayoutBuilder, while both groups remain mounted.

The active editor keeps its state, draft, selection and primary
focus. Flutter updates native geometry/style without reopening
the text client. The Incular runtime retains the same client ID,
sends a caret-rectangle update to it, and emits no attach,
clear, show or hide command. The very next packet with the
same two tags updates only the new peer, leaving the old peer
and active draft untouched. This runs the actual tagged channel
handler, not a simulated list of eligible IDs.

All 22 mounted autofill, group disposal and text-input lifecycle
checks passed. This authored composition adds no registration
credit. The Dart fixture imports the helpers from
`mounted_autofill_test.dart`; stage those two test files together.
