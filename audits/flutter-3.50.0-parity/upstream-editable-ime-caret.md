# Editable IME candidate anchor

Pinned `widgets/editable_text_test.dart:6593,6635,6653,6673` passed.
The native comparison reads the real runtime text-input command
queue. With Ahem at 14 pixels, the caret at the end of 50 characters
is (700, 0) and 2 × 14 pixels, and moving to the beginning sends (0, 0).
An unchanged frame does not resend the rectangle.

Selections 10→30 and 30→10 anchor the same client at x=140. The
directional selection endpoints still reach the client unchanged,
and the visual endpoint of the forward selection stays at x=420.
Moving the logical selection start to 12 moves the host anchor to
x=168 without reconnecting. On the unchanged baseline the forward
selection placed the host at x=420, and the collapsed caret was sent
as a one-pixel rectangle rather than its actual two-pixel width.

The runtime now uses the normalized selection start for the IME,
separate from the visual endpoint used by caret reveal and menus.
Paint and the host use the same cursor dimensions. This comparison
ends at the command queue; it does not assert OS candidate-window
placement or the separate marked-text channel.

All 53 focused native runtime, caret paint, and editor geometry cases passed.

## Perspective around a focused editor

A pinned design-neutral Android-policy probe records the unchanged
local caret (140, 0, 2, 14) and Flutter's editable transform. Projecting
it gives a left edge of 140/1.14 and then 140/1.28 after a camera-only
update; the local caret and active client remain the same.

The native host initially received the flat left edge of 140. It now
gets the world rectangle on attachment and exactly one caret-only
update when the perspective changes. The real mounted editor keeps
its primary focus and client ID. The ordinary affine, visual
selection, and logical-start IME behavior stays unchanged.

The pinned probe and all twelve focused native caret, clipping and
projective pointer tests passed. This verifies the native command
boundary, not a physical keyboard or the optional Flutter wire
adapter's transform. It adds no upstream registration credit.

### Optional Flutter protocol host

The embedded host used to replace the editor's projective entries
with an affine approximation. It now sends all sixteen paint-matrix
entries in `TextInput.setEditableSizeAndTransform`, both before
first show and on later geometry-only changes. The caret still uses
its local coordinates; projecting it again before serialization
would apply the transform twice.

The mounted wire regression checks the actual 0.01 → 0.02 matrix entry
and unchanged editor width and height. The second frame sends only
the geometry message on the same client, and a repeat sample is
silent. All 42 focused protocol, keyboard and native caret checks
passed with both pinned fonts present. This covers the wire and
native-command boundaries, not a physical keyboard.

## Touch chooses the painted character under perspective

A real Android-policy touch lands at (75, 12/1.12), the painted
location of local glyph coordinate (84, 12) in a pinned Ahem
editor. Flutter focuses the editor and places the caret at
offset 6. Incular also found and focused the correct editor, but
its flat text-position lookup selected offset 5.

The editor now maps that view point back onto the painted plane
before applying its usual padding and content scroll offsets.
The pinned reference and all 27 focused native pointer, caret,
keyboard and perspective tests passed. This verifies a real
touch down/up; it does not assert every drag or wheel policy under
perspective and adds no upstream registration credit.

## Android cursor-update subscription

The [pinned Android input connection](https://github.com/flutter/flutter/blob/ab2912035e160d9cad6306df307576da6128ebdb/engine/src/flutter/shell/platform/android/io/flutter/plugin/editing/InputConnectionAdaptor.java#L218-L238)
supports immediate and ongoing cursor notifications to the input
method. Its `CursorAnchorInfo` contains selection and composing text
in Android's UTF-16 offsets, without a projected insertion marker.
The [Android input connection contract](https://developer.android.com/reference/android/view/inputmethod/InputConnection#requestCursorUpdates(int))
lets a later request turn monitoring off.

Incular's Android shell previously only sent `updateSelection`.
It now supplies the cursor subscription on each live connection.
The immediate flag sends one snapshot; the monitor flag follows
committed mirror changes, and a request without that flag stops
monitoring. A retired connection cannot read or publish the
replacement's text or hand down its subscription. A missing or
invalid composing range is reported as an empty composition.

The full Kotlin shell compiles against Android API 35. The JVM
fixture exercises the production subscription and payload with
reversed selection, a composing emoji, changed and invalid
composition, every immediate/monitor combination, and retirement.
Run it with `run-android-ime-jvm.sh /path/to/android.jar`.
This verifies the Kotlin subscription and payload, not dispatch
on a real device or candidate-window position. Android still does
not consume the separate `SetCaretRect` command. No registry cases
were added.

### Text snapshots for Android fullscreen keyboards

The same pinned input connection responds to `getExtractedText`
with the whole text, selection, and full-snapshot offsets. It
supplies spans when requested and associates ongoing updates with
the caller's request token. Incular now implements that host request
instead of inheriting the platform's base implementation.

The production subscription's JVM checks cover a reversed UTF-16
selection, styled and plain snapshots, the monitor token being
replaced, stopping monitoring, a null request, and a retired
connection that can neither read nor publish. The fresh connection
does not inherit a token. The same test runner compiles the whole
Android shell and runs both IME subscription fixtures. A fullscreen
keyboard program itself was not run; this adds no upstream cases.
