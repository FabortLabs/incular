# Mounted editable length limits and IME composition

All eight pinned `widgets/editable_text_test.dart` registrations in
the Length formatter group passed. Native retained editors receive
whole-value input from their actual active text client. The replays
check deferred commit truncation, immediate enforcement, rejection
when already full, a composing range beyond the retained value, a
joined family emoji counting as one grapheme, and insertion in the
middle of a composing value. Both text and UTF-16 composing bounds
are compared. No production change was required.

The original Flutter scenarios call the mounted state's direct API
without focus. An additional pinned raw-widget probe focuses the editor
and sends valid collapsed selections at the composition end, matching
the native host fixture. It passed on Android, Fuchsia, iOS, Linux,
macOS and Windows. Android and Windows enforce the limit during
composition; the other native platform policies defer while the
composing range remains valid. The native matrix uses the matching
public default policy for each target. This comparison does not
include the browser engine or focused packets with an unset selection.
Eight focused native tests passed.
