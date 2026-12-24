# Native system font notifications

Pinned Flutter `painting/system_fonts_test.dart:40,66,215` passes.
Incular now accepts the same `fontsChange` system message. Its mounted
paragraphs and raw editable text remain clean when the message arrives,
then are marked dirty at the next frame's transient boundary. They
relayout and repaint without rebuilding their widgets. A notice that
arrives during transient callbacks leaves the current text layout valid
and is applied on the following frame, not during the current layout.

Successful local and application font registrations are restored in
their original order when the platform collection is rebuilt. Existing
layout handles remain readable; two unprocessed notices refresh the
collection once. An engine that opted out of system faces is unaffected,
as are non-text render objects. Sixteen focused checks passed, including
five existing platform memory-pressure tests and four package-font
checks. These tests exercise explicit native notification delivery; they
do not certify automatic detection by each operating-system adapter.

## Deferred custom text layout

The unchanged :46 original passed. Its custom render mixin keeps the
current text layout valid immediately after the system message.
Incular's custom single- and multi-child delegates can opt into
deferred font relayout explicitly. The mounted native fixture caches
real shaped text in both delegates. Both cached layouts remain
readable before the next frame, then both refresh exactly once without
rebuilding widgets. The opted-out peer and following idle frame do not
relayout. The descriptor API differs from Dart's mixin, so this is a
paired mismatch.

The previous paragraph/editor tests hit an existing brittle aggregate
count: a window's viewport is also part of application layout, and both
assertions failed the same way on the unmodified source. The replacement
tests check the actual retained leaf's text line storage before and
after the notice, unchanged measured geometry, and no eager layout.
All 26 focused Rust system-font and custom-layout checks passed.

Pinned :73 now pairs: the real system channel synchronously marks a
Banner paint-dirty without moving the deferred paragraph layout boundary.
The mounted test inspects both dirty flags and existing paragraph
metrics before the next frame, then checks the same banner repaints
and clears its paint flag. Design-system controls stay out of scope.

The registration at :46 asserts one thing: after the system message, and
before the next frame, the text layout of a custom render object is still
valid. The native delegates pass the same check, so it is recorded as a
match. How a render object opts in, a mixin in Dart and a delegate method in
Rust, is not part of what it observes.
