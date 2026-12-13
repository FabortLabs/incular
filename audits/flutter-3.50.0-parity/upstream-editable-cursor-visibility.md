# Editable cursor visibility and focus

Five pinned originals in `widgets/editable_text_cursor_test.dart`
passed. The renderer-neutral runtime checks:

- The configured 10×10 cursor with radius 2 reaches the retained rounded
  paint command.
- An explicitly hidden cursor emits no caret paint even while its editor
  has focus, including the three 200 ms checkpoints.
- Blur stops cursor paint and animation demand; requesting focus again
  restores the cursor on the same retained editor.
- Toggling visibility off, on, and off changes the caret without replacing
  the render ID or stealing keyboard focus.
- An initially unset selection in an autofocused scope collapses at the
  end of `hello world`; the focused editor paints the first caret.

All 10 focused runtime caret and focus tests passed. The rounded paint
assertion is not a rendered-pixel golden. Exact repeated blink phase
timing is a separate audit slice.

## Caret blink cadence and timestamped keyboard input

Three exact originals ran, including both desktop key-transit
expansions. The runtime now samples the focused cursor on the frame
clock and schedules the next alpha change on its existing deadline
channel. Previously a wall-clock sample occurred only during an
unrelated repaint; the retained cursor could freeze while idle.

The native tests inspect the actual paint stream before each of
Flutter's discrete opacity keyframes, including the return to full
opacity after 1 s. Non-animated opacity toggles every 500 ms, but
40 successive checkpoints request no continuous animation frames and
perform no new layout. Timestamped left/right presses on the macOS
shortcut path keep the cursor on for another 500 ms; it switches off
on the final edge. Native input normalizes the upstream transport
variants to one key event. An authored case verifies hiding or blur
disarms the timer and showing again restarts the visible phase without
losing focus. All 15 focused runtime and text tests passed. This
validates runtime deadlines and paint commands, not a compositor
screenshot or a separate mobile/web host wake test.

## Deterministic cursor mode

The exact pinned debug-deterministic original passed even with opacity
animation enabled. The native fixture keeps the focused multiline
cursor fully painted through and well beyond an ordinary fade cycle,
without active animation or a pending cursor deadline. Disabling the
flag starts a fresh normal blink without changing focus. Incular
scopes the debug setting to one runtime so tests and unrelated windows
can coexist; Flutter uses a process-wide flag. All 10 focused native
cursor tests passed.

## Vertical placement of explicit caret heights

Both non-Apple originals passed across Flutter's Android, Fuchsia,
Linux, and Windows variants. The native renderer-neutral fixture
uses a 16 px line. A 4×12 caret paints from y=2; a 4×24 caret paints
from y=−4. Previously the tall caret started at y=0 because its
vertical offset was clamped, misaligning it with the text. The same
calculation is used by the IME caret rectangle. All 19 focused
native tests passed (including the Ahem-backed IME geometry tests).
Apple's taller caret convention and native GPU pixels are not
part of this result.

## Local caret geometry and trailing whitespace

Two exact pinned originals passed. Deleting `12` to the empty string
keeps the caret's top and height and shifts its left position inward
with center alignment. The native query reports the actual two-pixel
painted caret, not the existing one-pixel global selection marker.
The native fixture verifies both the local paint and the marker's
projection through an enclosing 8 px translation.

A centered multiline editor with 1,000 trailing spaces now keeps its
13×17 cursor at x=786 on the first line of an 800 px box, with one
pixel left after the caret. Previously the native shaper's trailing
advances put the caret paint at x≈4,828. Painting and the local query
now apply the same wrapped horizontal bound. The single-line path
still allows horizontal scrolling. All 30 focused native cases
passed, including the Ahem-backed IME geometry beforehand and after
the retained cursor change.

## Persian IME input and trailing space

Pinned `widgets/editable_text_test.dart:586` passed. The native
runtime accepts the same four updates on a mounted RTL Android
editor, through its TextInputClient channel with UTF-16 offsets
1, 2, 3 and 4. Each resulting local painted caret position is
strictly left of the previous one, including the final space.
Focus is retained and the controller preserves the full `گیگ `
value. The test compares direction of motion, not particular
glyph advances across renderers. Sixteen channel tests and two
native caret geometry checks with the pinned Ahem font passed.

## Painted caret width at bidi boundaries

The [pinned mixed-direction probe](reference-probes/test/editor_painted_rtl_caret_test.dart)
uses both paragraph directions, cursor widths 1, 2, and 5, and both
affinities at the same Latin/Hebrew boundary. The same logical offset
can belong to either writing run. Flutter places the full caret to the
left of an RTL run's insertion edge, rather than placing its left side
at that edge as it does for an LTR run.

The native baseline was one pixel too far right with a width-one
cursor. The painted caret, local editor query, and downstream IME
rectangle now match the pinned width and origin. The one-pixel
position/selection marker remains on the logical edge; changing the
cursor width must not move the text or its selection point. The
previous single-line handwriting mismatch at x=727 now matches
Flutter at x=725, both before inserting the box and during handwriting.
The adjacent RTL overflow, Persian input, Scribble, and floating
caret tests passed (76 native cases overall). The fixture compares
laid-out geometry and the painted command, not a GPU pixel capture.
No new upstream registration is counted.

### End of a mixed-direction paragraph

In the same pinned fixture, a downstream caret after `ABCאבג` belongs
at x=84, the paragraph's visual end, not at x=42 between its two
writing runs. An upstream caret at that exact byte still attaches to
the last glyph's trailing edge at x=40. In an RTL paragraph ending
with Latin text those positions are x=711 and x=755. The reference's
RTL trailing-space cases account for the hanging glyph too.

The native baseline painted the first downstream case at x=42. It
now uses the paragraph's visual end only for the physical downstream
caret, preserving upstream affinity and logical selection geometry.
Both pinned cases and 77 focused native caret, editor, keyboard and
handwriting checks passed. This authored case adds no registration.

The [pinned pixel probe](reference-probes/test/editor_bidi_cursor_raster_test.dart)
then switched the same focused caret downstream, upstream, and
downstream in both writing directions. Text is transparent to isolate
the caret. Every actual pixel in all six 120 × 20 captures matched on
Flutter and Incular's required Vulkan WGPU path: only the expected
2 × 16 red rectangle appeared, with no residual pixels at its previous
position. The adjacent clipboard caret raster test also passed. This
does not claim matched glyph-edge rasterization.

### Revealing the caret in a narrow right-to-left editor

The [pinned narrow-editor probe](reference-probes/test/editor_narrow_rtl_caret_reveal_test.dart)
moves the focused caret to the two logical ends through host edits and
resizes from 60 px to 41 px. Its attached controller reports
108 → 0 → 0 → 127 px. The local caret left edges are 58 → 0 → 0 →
39 px, wholly visible in both widths.

Incular left that controller at zero and reported caret x=−113 after
moving to the logical end. It had aligned wide RTL glyphs at negative
content coordinates, while the attached controller could only scroll
through positive offsets. The controlled single-line editor now
aligns overflowing text within its natural extent and reveals the
entire physical caret rectangle. The local query, painted caret and
controller positions match all four reference samples. Focus, retained
editor and text client survive the resize; no widget or input client
is replaced. The narrow regression plus 36 nearby native cases passed.
Fixed-offset and controller-free fields are outside this comparison.

The follow-up runs the same four positions without supplying an
app-owned controller. That baseline clipped the whole caret at x=−2
at the logical end. The default and explicitly controlled editors now
share the same horizontal coordinate origin. Both match the four
pinned caret rectangles. A manual jump to 100 px still holds, even
when it puts the caret outside the viewport; explicitly bringing the
caret into view then restores 127 px and x=39 without changing focus
or reopening text input. Both pinned variants and 68 focused native
checks passed. Explicit fixed offsets retain their separate behavior.

At the manual 100 px scroll position, both fixtures replace the
controller with one whose initial offset is 17 px, remove it, and
reattach the first. The live 100 px position and caret x=66 are kept
rather than reapplied from the new configuration. No retired
controller remains attached, and the same editor and text client
survive. Both pinned variants and 11 focused native caret and
controller checks passed without another production change.

### Automatic reveal when the cursor is hidden

A real host text edit in the pinned narrow editor moves its selection
to the start without calling the explicit reveal method. Flutter
scrolls to 122 px whether the caret is shown or hidden. Incular used
to scroll to 124 px when it hid the caret, treating the right-hand
insertion edge as though it were the left side of the caret.

Horizontal reveal now uses the physical cursor bounds independently
of whether it paints them. The retained editor scrolls to 122 px and
reports caret x=58 in both modes. The hidden mode emits no cursor
paint; the visible mode paints the exact reported rectangle. Focus
and the existing keyboard client survive. Three pinned authored
cases and 37 focused native checks passed.
