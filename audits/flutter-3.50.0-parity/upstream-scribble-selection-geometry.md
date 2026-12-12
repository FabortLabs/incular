# Mounted editor handwriting geometry

## Focus and connection lifetime

The pinned iOS variant of `widgets/editable_text_scribble_test.dart:34`
passed on the Linux Flutter runner. The corresponding native test first
failed because an attached editor sent no character bounds. With the fix,
its actual mocked Flutter host receives five local 14 × 14 glyph boxes
for `Text1` at x = 0, 14, 28, 42, 56. Each carries its UTF-16 start
and text direction. Settled frames and blur send no rectangles. The same
bounds are sent on refocus with a fresh input client.

The opt-in host reads retained layout, not the accessibility string or a
measurement of the unlaid-out controller value. Stable layout and paint
geometry reuse the computed bounds; the individual host connection owns
wire deduplication. The focused Scribble, composing geometry and full
Flutter input channel targets passed (20 native tests). This comparison
does not exercise a physical Apple Pencil, native UIKit delivery,
Scribble focus discovery, handwriting placeholders, or the user-driven
scroll gesture lifecycle.

## Visibility, platform gates, and geometry changes

Pinned iOS cases :496, :654, and :700 all passed and are paired.
Disabling handwriting sends no rectangle on show or a later frame,
and a 13 px viewport with 0.5 px scroll still sends all five 14 px
boxes crossing both vertical edges. The mounted host also stays
silent for its browser protocol and non-iOS platforms while ordinary
keyboard show still succeeds.

The native :496 comparison retains the same client and uses a host edit
with real UTF-16 offsets. It verifies exact rectangles after wrapping to
20 px, clipping to 45 px, aligning to x=5, and jumping the attached
scroll controller 14 px. The rectangle ending exactly at the top edge
is included. An unchanged rebuild emits nothing.

With the pinned missing-glyph advances, the family emoji reports the
original 42 × 14 rectangle at (0, 70), as one grapheme starting at
UTF-16 offset 5. A separate system-font run verifies that the host
reports the actual geometry of the shaped family glyph, not a fixed
42 px width. The test font preserves each scalar and zero-width joiner;
it changes only fallback glyph coverage to reproduce the isolated
Flutter test environment. Both runs operate on the mounted editor and
same text client, not a synthetic list of rectangles.

The unchanged pinned :496 and 77 focused native Scribble and painter
checks passed. This compares the host method payload; it does not
exercise a physical iOS device.

```sh
python3 audits/flutter-3.50.0-parity/extract-flutter-test-font.py \
  --emoji-caret-fixture .tmp/flutter .tmp/FlutterTest-emoji-caret.ttf
INCULAR_FLUTTER_EMOJI_CARET_FONT_PATH="$PWD/.tmp/FlutterTest-emoji-caret.ttf" \
  cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_scribble_selection_rects -- --test-threads=1
```

## Selection-change cause during a handwriting interaction

Pinned iOS case :134 passed. The installed native text-input binding
now reports `StylusHandwriting` for a selection-only update between the
host's interaction-began and interaction-finished messages. The mounted
callback reports ordinary keyboard selection before and after that
interval. An identical packet emits no selection callback, and updating
the actual text during the interaction still reports a keyboard edit.
The four binding and 16 whole-editing-state tests passed.

## Toolbar stays mounted across duplicate show requests

Pinned iOS case :795 passed. The native test starts handwriting
and changes the selection through the installed host channel.
No toolbar appears until requested. Its first show succeeds; a
duplicate returns false, leaving the same keyed overlay mounted
across two further frames. All five focused binding tests passed.

## Discovering and focusing mounted editors

Pinned iOS :186 and :225 passed. The native binary messenger now
discovers retained editors without requiring an embedder to register
each one manually. The query returns the active view's real transformed
bounds. It rejects an edge-only intersection, a covered field, a
read-only field, and a field with handwriting disabled. It also rejects
an identifier retired by unmounting even after a replacement mounts.

The host focuses an unfocused editor by its returned identifier and
global point. Selection is collapsed at that position, its callback
reports `StylusHandwriting`, and the focused editor has a text input
connection. The initial character bounds are sent after editor
geometry and before keyboard show, consistent with Flutter's first
geometry pass. Explicit registry clients remain supported. Eleven
focused native tests passed across binding, geometry, and keyboard
ordering. Handwriting text placeholders remain open (:327 and :410).

## Bounds pause during a user drag

A pinned authored iOS probe drives the inner editor with a real
touch scroll. While Flutter reports a non-idle user scroll direction,
no selection rectangles are sent. On release, the next reported
snapshot starts farther into the text. The mounted native script
likewise receives no handwriting boxes while the editor's own finger
drag is active, then sees the changed boxes on the same client and
no repeat on the settled frame. Caret and composing updates are
separate from this gate. Five native handwriting and four toolbar
scroll tests passed. Fling direction remains outside this check.

## Transient inline boxes in text layout

The authored pinned `editor_scribble_placeholder_layout_test.dart`
captures the visible layout of short, 14 px LTR editable text in an 800 px
view. A one-line field reserves a 100 px box. A multiline field uses a
zero-width placeholder followed by a viewport-width box, with breakable
space hanging at the end of that line. The next letter begins at x=0,
y=28, not x=14. The authored reference verifies the actual caret and
space rectangles too, independently of the two original span checks.

Incular's text-engine tests now lay out actual temporary boxes and keep
every exposed byte range in the original source. They cover an accented
letter and supplementary character beside the insertion, and an isolated
inline row followed by a breakable space. The isolated row previously
leaked Parley's empty-glyph sentinel into the caret range. Six focused
text-engine cases passed. This paragraph-level comparison does not cover
right-to-left whitespace, host presentation, or physical Apple Pencil
input, and on its own does not raise the paired upstream count.

## Mounted handwriting placeholders

The pinned iOS registrations at `widgets/editable_text_scribble_test.dart:327`
and `:410` and the two authored geometry probes passed. Flutter's real
insert and remove method calls now reach the attached Incular editor
through its installed text-input binding. Single-line and multiline
editors reserve the same one or two temporary inline boxes. The retained
geometry agrees with Flutter's exact caret, hanging space, and first
suffix glyph bounds, including the multiline caret at (0, 13) and
suffix at (0, 28). Removing the slot restores the original bounds.
The controller text, selection and composing state remain unchanged.
The opt-out and a stale client are no-ops. Sixteen focused runtime tests
passed, including existing caret paint, Scribble rectangle, and input
connection cases. This does not exercise Apple Pencil/UIKit hardware. The separate
emoji-fallback comparison for :496 is described above.

## Bounds pause during touch momentum

The pinned authored iOS probe `scribble_fling_idle_test.dart` sends a
fast upward gesture into a mounted multiline editor. The scroll offset
continues increasing after release, user scroll direction remains
non-idle, and no `TextInput.setSelectionRects` message is sent until
the position settles. The native red case stopped at finger-up.

Incular now uses its iOS velocity estimator and existing ballistic
simulation for a bounded vertical editor fling. The live user-scroll
gate carries through momentum, so the same editor and text client
publish one changed handwriting snapshot on settle. A held release
still stops immediately. An external controller can supersede the
fling; the old motion does not overwrite its jump or its bounds.
All 21 focused native cases passed. This comparison does not add an upstream registration or establish
parity for the edge bounce, carried momentum, physical Scribble input,
single-line editors, or other platforms.

## Right-to-left handwriting placeholders

The [pinned right-to-left probe](reference-probes/test/editor_scribble_rtl_placeholder_test.dart)
inserts and removes placeholders inside a Hebrew run in single-line and
multiline editors. In the single-line case the suffix moves left 100 px,
while the caret retains its prior position. The native baseline moved
the caret left by 100 px too, to the far edge of the reserved box.

With multiple lines, Flutter puts the 14 px space at (-14, 14), the
caret at (797, 13), and the first suffix glyph at (783, 28). The native
baseline left the space on the suffix line and put the caret at x=0.
Incular now moves the space to the placeholder line and anchors the
caret on the box's logical leading edge. Those three multiline
rectangles match exactly. The single-line suffix rectangles match
as well. The separate 2 px difference in the single-line caret
was resolved by the [painted caret width correction](upstream-editable-cursor-visibility.md#painted-caret-width-at-bidi-boundaries).

Both pinned variants and 45 focused native cases passed. The native
comparison runs through the installed handwriting method channel and
keeps the same editor, client, text, and selection during the change.
It uses the existing pinned bidi font fixture to match glyph advances.
No physical UIKit/Apple Pencil behavior or new original registration is
claimed.
