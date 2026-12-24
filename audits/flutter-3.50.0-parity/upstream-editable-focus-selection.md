# EditableText selection when receiving focus

Pinned Flutter 3.50.0 `ab2912035e`. Five registrations in
`widgets/editable_text_test.dart:17330,17552,17581,17613,17645` were run
in every native-runner platform variant (27 invocations).

- Desktop Tab into a single-line field selects all; on Android and iOS
  it initializes an unset caret and keeps a moved caret on revisiting.
  A multiline field keeps its caret on both. The Rust port uses actual
  caret geometry for the two repositioning taps. Before the repair,
  desktop Incular collapsed at the end instead of selecting all.
- An explicit false override keeps the original caret even on desktop;
  true selects all on either platform category. Clicking an editor
  itself still chooses a caret rather than selecting its entire text.
- EditableText's own autofocus is internal. It initializes the caret,
  not an all-text selection. Inactive/resumed retains that selected
  field and caret; a later Tab to another field still selects all
  on desktop.

Rust asserts the portable policies for Linux, Windows, macOS, Android
and iOS, using the same mobile behavior Flutter exercises for Fuchsia.
No Fuchsia host or browser document-root traversal test ran. The
reference uses the original app fixture, but only EditableText focus
and selection are in scope. Forty-five focused Rust checks across
editor, touch, keyboard, platform text input and initial-focus paths
passed. OS window focus interception remains separate.

## Programmatic text replacement with an invalid selection

Original `widgets/editable_text_test.dart:17439` passed: after focus was
established, replacing the text synchronously moves an invalid mobile
selection to the end. Incular previously left it unset. An authored
neutral Flutter probe also checks desktop select-all and absence of
repair after unmount. Rust additionally verifies that replacing the
controller in a still-focused editor transfers the policy.

Eighteen focused runtime checks, ten general controller checks, and
seven value replacement-boundary checks passed. Two assertions in
`editing_copies` still conflate caret collapse after a controller
user edit with value-level range remapping; both failures were reproduced
on the unchanged baseline. No browser or native host was required.

## Obscured code-point movement and deletion

The pinned obscured-editor registration :17767 and the retained Rust
keyboard comparison agree on every arrow and Backspace. The family
emoji's UTF-16 caret positions are 8→6→5→3→2→0 and back. Backspace
then removes each code point, including each zero-width joiner,
instead of treating the family as one grapheme. The Rust assertion
converts actual UTF-8 caret positions to UTF-16 only for comparison.

Pinned :17872 now pairs through real timed touch input and keyboard
events. In the masked family emoji the seventh bullet is an actual
collapsed UTF-16 caret, both in the controller's Flutter coordinates
and on screen. Left moves to code unit 6, Right to 8, and Backspace
removes the whole final scalar and leaves the caret at 6. The safe
byte editing value never slices into the scalar. The collapsed caret
metadata is separate from ranged edits and from the strict IME wire
validation. All 25 focused obscured-editor and text-channel cases
passed. A separate authored desktop probe confirmed that programmatic
text replacement selects the entire value; Backspace there deletes all.
With an explicitly collapsed caret, the unobscured editor instead
removes only the emoji grapheme. The older Rust repeat test now
sets that caret before checking its grapheme expectation.
The two focused Rust comparisons and the corrected repeat test passed.

## Default mask geometry and accessibility

Flutter's default mask displays one bullet per UTF-16 code unit.
Before the repair the portable editor shaped 13 asterisks for
`é👩‍💻`, because its model uses UTF-8 bytes. It now shapes six
bullets, projects caret and selection positions between the two
coordinate spaces, and maps pointer hits back to valid source
boundaries. The equivalent plaintext bullet run matches the
obscured run's glyphs and caret rectangles in each framework.
A partially composed value also stays masked without replacing the
committed source text. A collapsed hit inside a surrogate pair keeps its exact displayed
caret while its portable byte coordinate remains a valid scalar edge.

The retained accessibility value is now masked too, including
when toggling obscuring on an existing field. Native accessibility
projections still suppress password values; the editor controller
and input client keep their unchanged source value. Two pinned
originals (:5423,:5482) ran; the exact neutral editor action
inventory is compared below. The authored pinned mask-geometry
probe adds password glyph and caret evidence without counting a
new original.

Forty focused Rust tests passed, including the retained toggle,
platform text input, spell checking, and keyboard deletion.

## Configurable obscuring character

The pinned :5607 original now pairs. The editor accepts a typed
mask character and shapes 24 hashes for the original 24-character
ASCII fixture. An authored Flutter control and Rust counterpart
also replace the mask on a retained editor, using a non-ASCII BMP
glyph for a six-unit password. Glyphs, projected caret, a pointer
hit, and the masked semantic value continue to agree with the
selected mask, without changing the controller text. A supplementary
character is rejected since Flutter requires exactly one UTF-16 unit.
Both authored cases and 45 focused Rust tests passed.

## Accessibility cursor movement and retained editor actions

Five pinned `widgets/editable_text_test.dart` cases now pair:
`:4893` for the beginning/middle/end action inventory and
`:4971,5077,5191,5308` for moving and extending selection by a
character or a word. The retained runtime now advertises the correct
directions for the caret and routes the actions to the editor,
skipping whitespace between words. It preserves the anchor only when
the caller requests extension. The native probes dispatch the same
action sequences at the same offsets without pretending to use an
operating-system screen reader.

Both password originals also ran. The
[neutral Flutter probe](reference-probes/test/neutral_password_semantic_actions_test.dart)
asserts zero actions on the unfocused leaf (plain and obscured).
After the retained focused toggle it asserts the exact mask:
SetText, SetSelection, and backward cursor movement by character
and word. The [native tests](../../crates/incular-runtime/tests/flutter350_password_editor_semantics.rs)
assert those same actions. An assistive technology can still focus the
editor, through a separate flag on the node, so nothing is lost by leaving
Focus out of the list. The value is
24 bullets, the caret lands at 24, and no retained semantic value
or label contains the underlying password after the toggle.
Password navigation uses the mask, not the secret's word boundaries.
No OS screen-reader routing or design-system wrapping tree is claimed.

## First-frame editor focus

The pinned `rendering/editable_test.dart:815` verified that the editable
starts focused and clears focus on update. The native runtime regression
checks that autofocus is visible immediately after mounting, before layout.
The first frame paints the configured caret. Unfocusing clears both the
runtime and focus-node state and removes the caret without remounting or
changing the text. All three focused runtime cases passed.

## Obscuring restored on a focused mobile editor

Pinned `widgets/editable_text_test.dart:18939` passed for iOS, Android,
and Fuchsia. The mounted native iOS and Android-policy tests submit
three successive real platform text updates. They compare actual
paint glyphs through masked, plain, and masked-again frames. Every
glyph is masked after restoring the option. The same field stays
focused and the text and caret are unchanged.

The follow-up enables the host preference before inserting the text. It
checks the genuinely revealed glyph, then restores obscuring on the
retained editor without reviving the echo. See the
[final password-masking comparison](upstream-editable-system-password-masking.md).

## Focus requested by an unchanged editor value

The exact pinned web-only `editable_text_test.dart:17485` passed in
headless Chromium. The native retained comparison mounts an editor with
`Text1` and an unset selection, submits the same editing value as a user
action, and verifies that neither focus node is granted focus before the
frame. An intervening request wins, and the subsequent external request
to the original editor selects all five characters.

The origin belongs to the individual pending focus request, not the
editor's next arbitrary focus change. Internal requests that actually
win do not select all. A newer request for the same editor restores the
external policy; a user edit callback can also move focus elsewhere
without the earlier edit stealing it back. The Rust comparisons exercise
the common Runtime with the same select-all default as Web; they do not
claim a separately built Incular browser backend.

The pre-existing native `tabbing between fields` caret regression
reproduced identically on the last published revision, so it was
isolated from the focused run for this change. The remaining seven
focus-selection, five hosted focus and thirteen input lifecycle
checks passed. The caret regression needs its own follow-up.


## Raw iOS taps keep an exact caret

All six pinned target variants of `editable_text_test.dart:17330`
passed. Before the fix, the native test passed a point that mapped
to caret 4, but its iOS touch event selected the nearest word edge at
5. This was not geometry rounding or a missing frame: the same
result reproduced on the previous published revision after layout.

A bare EditableText now uses the renderer's precise selection for
an ordinary iOS touch tap. Styled input wrappers explicitly keep
their existing platform touch policy, including word-edge selection,
retaining a selected range, and spelling toolbar interactions.
The raw field, pointer-selection and spell-check regressions all
passed (8, 7 and 7 respectively). This change does not audit the
styled wrappers' visual design.

### Exact masked caret on the attached text-input wire

The authored Flutter `obscured_editor_utf16_wire_test.dart` passed and
observed actual TextInput.setEditingState arguments for columns 7, 6, 7,
and 8, with no duplicate update after an unchanged frame.

The mounted native masked-family regression now attaches a recording
Flutter-compatible text host and checks the same four values after the
actual tap and arrow events. Before the fix, the controller and painted
caret reported column 7, but the outgoing message reported byte-aligned
column 8. The shared wire encoder now reads the controller's exact UTF-16
selection (including unset, direction, and affinity). Its native drawing
and UTF-8 edit boundaries are unchanged. All 28 focused masked editor,
full text-input channel, and mounted autofill checks passed. This is extra
evidence for the existing pair and does not increase the original count.
