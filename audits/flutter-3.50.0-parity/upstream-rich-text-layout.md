# RichText and inline child layout

Pinned Flutter: `3.50.0` (`ab2912035e160d9cad6306df307576da6128ebdb`).

- `widgets/rich_text_test.dart:169` mounts an 800×600 surface with an
  `IntrinsicHeight` paragraph and a full-width inline row between “Start”
  and “End.” Flutter and Incular use 16-pixel text, a 16-pixel inline box,
  and produce a 48-pixel intrinsic height. The native regression also
  checks the individual line heights and the inline box at y=16.
- `widgets/rich_text_test.dart:313` mounts a rich paragraph on a zero-size
  surface. The native test checks the actual render bounds and runs the
  retained compositor at zero size without an error.

The paragraph previously used baseline alignment by default instead of
Flutter's bottom alignment. After correcting the default, the synthetic
zero-width shaping character still added one pixel to the otherwise
inline-only line. The engine now measures such a line using its actual
bottom-aligned boxes before applying strut and snapping line geometry.
No renderer change is involved. The authored pinned
`widget_span_line_metrics_test.dart` also isolates the line height at
several box heights. This is not a claim of exact per-font baseline or
mixed-script inline coverage.

```sh
INCULAR_FLUTTER_AHEM_PATH="$PWD/.tmp/flutter/packages/flutter_tools/static/Ahem.ttf" \
  cargo test -p incular-widgets --test flutter350_rich_text_layout
```

## Ellipsized inline children

The authored pinned `ellipsized_inline_widget_presentation_test.dart`
mounts a rich paragraph without named spans and keeps the same green
inline child mounted across a width change. At 100 pixels, the one-line
ellipsis removes the placeholder's placement. Flutter does not paint the
green widget, send it a tap, or publish its annotation in the active
semantics tree. Widening to 800 restores all three. In Incular, the
missing placement previously became an origin offset but the child's
cached compositor layer remained attached. The retained paint, hit, and
semantic walks now use only placed inline children. The text annotation
does not speak the object-replacement marker.

The paired mounted presentation probe uses an explicit one-line cap.
The original empty spell-out registration at
`rendering/paragraph_test.dart:815` also passed, and the native
`flutter350_rich_paragraph_pronunciation` target verifies the mounted
empty paragraph has no pronunciation attributes or synthetic fragments.


## Unlimited line ellipsis

The original `rendering/paragraph_test.dart:755` now pairs with the same
100-pixel limit, a text-rendered inline child, and no line-count cap. An
ellipsized line is present but the child has no placeholder placement or
published semantic annotation. The retained semantics graph contains
only the paragraph's single spoken label.

The pinned `unlimited_ellipsis_wrap_reference_test.dart` separately tested
that explicit hard lines survive when they fit, the first over-wide hard
line is cut there, and ordinary word wrapping does not produce more
lines while unlimited ellipsis is active. The native text regression
checks the retained source bytes for all three. The earlier explicit
one-line variant still passes.

The authored reference also checks a three-pixel width, where the mark
itself cannot fit and no glyph is drawn, and a 4,096-character line, which
keeps only its first three glyphs at 45 pixels. The native stress
regression shapes at most four candidate prefixes instead of repeatedly
reshaping the entire hidden tail. It bounds the first candidate using
the already-measured clusters, then verifies the shaped ellipsis fits.
The same no-glyph check passes with or without an explicit one-line cap.
The reference's cluster-first cutoff is described in the
[pinned Flutter engine dependency](https://raw.githubusercontent.com/google/skia/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/modules/skparagraph/src/TextLine.cpp).

## Inherited span scaling and overflow state

Four exact registrations in pinned `rendering/paragraph_test.dart`
passed: :488, :494, :500 and :538. The mounted native paragraph now
applies the supplied RichText text scaler in retained lowering.
Previously the scaler was discarded there, even though the standalone
text descriptor could shape scaled spans.

With Ahem, a 1.3× scale on nested 10-, 20-, 20- and 10-pixel spans now
produces a 78×26 paragraph rather than 60×20. The individual retained
cluster widths are 13, 26, 26 and 13, and natural font heights agree
within 0.0001 logical pixels. The 1× control keeps the unscaled values.
The original 100-pixel overflow comparison distinguishes naturally
wrapped text from a one-line cap or ellipsis; only the latter two
report truncation. Seven mounted layout and seven adjacent comparison
and semantics tests passed.

## Foreground-only updates

Pinned `rendering/paragraph_test.dart:507` passed. The retained native
comparison changes “Hello” to “Hello World”, which requires layout,
then changes only the literal color from black to white. It verifies
that the same retained cluster allocation survives the recolor, the
layout count does not increase, and the actual glyph commands turn
white. The second native case swaps colors in two adjacent spans,
collapses them to a single color and restores mixed colors without
running layout. Only the foreground map changes; the classifier does
not reuse layout for changed source, shape or background attributes.
Both focused cases and 17 neighboring rich layout and text paint
cases passed.

## Retained paragraph positions and tight selection boxes

Three exact pinned `rendering/paragraph_test.dart` registrations paired:
:129, :146 and :165. Native pointer mapping uses actual laid-out line
tops and shaped caret stops. Tight boxes are queried from the retained
glyph layout, with each selected run's natural baseline-aligned box.
The mixed-size original yields four boxes, including 60..120 by
3.75..8.75 for the smaller run. The standalone TextPainter and retained
widgets now share the same geometry and indexed font-run lookup.

The pinned `rich_paragraph_variable_line_hit_test.dart` control uses
10-, 30- and 10-pixel lines. Native selection at (25,25) previously
landed on byte 11 of the last line; it now lands on byte 3 of the middle
line, as Flutter does. The public read-only selection path also stores
the corrected caret. This authored control does not add original
registration credit.

The fixture uses the exact embedded FlutterTest face and an isolated
font collection, like the pinned engine's `RegisterTestFonts` (which
disables system fallback). Its missing ASCII apostrophe must not pick
a larger host glyph and shift the second line baseline. Normal
application font discovery is unchanged. Four focused and fourteen
adjacent retained-widget cases passed, along with the standalone
painter, bidi and selection-span suites. Non-tight height/width styles
and caret metrics are separate cases.

### Caret metrics and word boundaries

The exact pinned :99, :118 and :252 registrations passed. A mounted
native paragraph now exposes the local caret origin and full height
from the same geometry used by standalone TextPainter. The caret
advances between bytes 5 and 25 on one line, then reaches the next
line at byte 50. The size-10 test reports a 10-pixel caret at byte 5.
Word queries use the laid-out paragraph's original text: the three
probes return `polished`, one space, and `Queen's`, even though the
embedded test font has no glyph for the ASCII apostrophe. The seven
retained geometry, seven selection-pointer and 55 standalone painter
and bidi checks passed. The latter suite's previously ignored case
was not run or credited.

## Live line caps, alignment, and hit affinity

The pinned `rendering/paragraph_test.dart:348`, `:377`, and `:1173`
registrations passed on Linux. At width 100, changing an existing
paragraph's cap from unlimited to one, two, or three lines yields
heights 130, 10, 20, and 30. The native comparison checks the same
retained render object and restoration to unlimited.

At tight width 100, changing a single 10-pixel glyph from left to right
alignment places its selection box and paint command at x=90 without a
box layout pass. The left and center controls place it at x=0 and x=45.
Incular previously measured the render tree again on this change.
For fixed-width paragraphs without inline children, changing between
non-justified alignments now shifts the existing lines, foreground,
backgrounds, clusters, and cached caret positions without reshaping.
The direct geometry regression compares fresh layout for RTL, wrapped
LTR, trailing whitespace, join controls, and an empty paragraph. Loose
constraints, justification, and inline-child updates still use the
ordinary layout path.

The exact hit at (42, 14) in `1234567` reports byte 3 with downstream
affinity, not upstream. The authored `paragraph_hit_affinity_test.dart`
also verifies just to either side, in both directions. At a shared
visual edge for one logical position, the leading edge of the next
glyph owns the precise hit. This does not resolve coincident bidi
stops that correspond to different logical positions.

The final two focused native targets passed 63 tests (one pre-existing
Unicode trailing-space case stayed ignored).

### Discretionary hyphens on a mounted paragraph

Pinned `rendering/paragraph_test.dart:401` passed: manual is the
default, assigning the same mode does not dirty layout, and changing
to hidden does. The authored mounted Flutter pixel probe verifies the
hyphen appears in the first line of `abc\u00ADde` at width 49, vanishes
in hidden mode, and returns in manual mode. Incular's mounted default
previously drew only the letters, although standalone TextPainter
already knew how to add the discretionary mark.

The retained Text and RichText policy now forwards the mode and reuses
the same discretionary glyph shaping. The native control inspects the
actual recorded glyph, that its first-line advance still describes
only the real text, and that the two-line height remains unchanged.
Three focused native targets passed 71 tests, with the existing
Unicode-space case ignored.

### Plain and selectable Text forwarding

Pinned `widgets/text_test.dart:1797`, `:1808`, and `:1816`
passed. The native mounted control uses the same `hy\u00ADphenation`
source, first with the default and hidden policy on ordinary Text,
then under an active selection area. It confirms the label really
participates in selection and verifies a 20-pixel source advance with
or without the rendered mark, rather than relying only on descriptor
values. All 12 retained-paragraph tests passed.

### Selection box height, width, and inline identity

Pinned `rendering/paragraph_test.dart:210`, `:621`, and `:660`
passed. The retained layout now supports tight or maximum height and
width for selection queries. It preserves run boundaries when max
height equalizes the boxes, uses the actual dimensions of each
placed inline child, and does not merge adjacent placeholders.
At width 160, the middle line gains a distinct x=130–156 extension;
the final line and an interior partial selection do not gain one.
The inline selection has exactly five boxes in both styles, with
text at y=4 in tight mode and y=0 in max mode.

The behavior checks use the
[pinned engine's selection-box implementation](https://raw.githubusercontent.com/google/skia/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/modules/skparagraph/src/TextLine.cpp#L1125-L1317).
Four focused native targets passed 75 tests; the existing
Unicode-space case stayed ignored. The explicit spacing and strut
height styles are separate from these three registrations.

### Selection height styles with leading and strut

The authored `paragraph_selection_height_styles_test.dart` pairs
all six height choices across three lines with an explicit text
height, a forced strut, and a non-forced strut. Leading can be
distributed above, below, or between adjacent selections, with no
extra region outside the first and last line. A 34-pixel strut line
with four pixels of added leading has a 30-pixel strut selection box.
The forced and non-forced cases have the same line height but
different spacing-aware boundaries, matching the pinned
[line metrics](https://raw.githubusercontent.com/google/skia/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/modules/skparagraph/src/Run.h#L435-L478).

When the strut option is requested without an explicit strut, each
run's corrected font height is used, not the natural tight box or
the whole line. A mixed 20-, 30-, and 4-pixel case verifies the three
distinct bounds. Native retained shaping keeps just those additional
metrics that cannot be recovered from its rounded line boxes.
Two authored Flutter cases and 73 focused native cases passed; the
existing Unicode-space ignore remains. No original registration count
was added here.

## Retained accessibility identity after live ellipsis

The pinned authored `live_inline_ellipsis_semantics_test.dart` verifies
that an inline control stays mounted through a 500 → 90 → 500 pixel
width change. Its label is absent, and neither its old position nor
the paragraph origin receives its tap while truncated. The same render,
screen position, and semantics ID return when the control fits again.

Incular already suppressed the unplaced child's paint and hits, but
republishing its label allocated a fresh generational ID for the same
mounted child. The retained graph now releases the unpublished node
data while reserving the live inline element's ID. A parked ID is not
enumerated, focusable, or available for action lookup. On placement
the fresh label, flags, and geometry return under the same framework ID.
Turning off semantics or disposing the element releases its reservation.
The native tests separately exercise the graph's removal/change
reporting and the mounted paragraph's paint, hits, and node identity.
The framework result does not claim stable remapped OS accessibility
IDs or new upstream registration credit.

The pinned probe and 39 focused Rust checks passed. An additional
widget semantics fixture, `first_semantics_pass_wires_parent_child_edges`,
fails with the merged label `parent\nchild`; it reproduced unchanged on
the previous master with this fix removed. That fixture is separate from
live inline placement.
