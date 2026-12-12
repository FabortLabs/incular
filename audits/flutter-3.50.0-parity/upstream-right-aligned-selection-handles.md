# Selection handles in a right-aligned overflowing editor

The exact pinned `widgets/editable_text_test.dart:7186` registration
passed. Its name says RTL, but the fixture right-aligns Latin text in
an LTR context. A neutral WidgetsApp probe retains that distinction,
the same string, a 100-pixel viewport, and the tap at (20, 10), using
unadorned selection handles. The collapsed tap followed by word
selection keeps the field focused, selects offsets 0 through 5, shows
both handles, and puts their endpoints at logical x = 0 and x = 70.

The mounted Incular control reaches the same result through real touch
tap and hold events. It verifies focus, the selection, both handle
directions, and the exact endpoint coordinates with the pinned
Flutter Ahem font. It compares the editor's geometry and interaction,
not the Material handle artwork. Scrolling individual handles out of
view is checked separately from this initial placement.

## Editable range handles under perspective

A pinned Android-policy WidgetsApp probe uses custom zero-anchor
handles on the Ahem range 2–8. Both mounted handle tips follow the
painted text at (28/1.14, 14/1.14) and (112/1.14, 14/1.14). The
editor keeps its primary focus. Incular previously reported the flat
first endpoint (28, 14). Projecting the endpoint alone still left
the actual artwork inside the editor's perspective layer.

The editor now projects each endpoint and clamps it in the editor's
local viewport. The implicit view overlay composites the custom
artwork above, not inside, the perspective layer. The mounted native
comparison checks focus, selection, handle endpoints, element
bounds, and one draw at each expected position after the editor's
projective paint stage. The custom Incular builder remains view-space;
this comparison does not assert matching Flutter handle artwork,
deformation, or backend pixels.

The pinned probe and 44 focused native editor, selection, pointer,
and overlay tests passed. This authored case adds no upstream
registration credit.

### Collapsed handle at negative perspective

A second pinned probe collapses the same editor to offset 5 and
changes the perspective coefficient to −0.01. It shows exactly one
handle at (70/0.86, 14/0.86). The native baseline used (70, 14/0.86):
the left edge of the caret's axis-aligned bound came from its top
corner, while the lower edge came from its bottom corner. The new
path projects the actual local line endpoint. The mounted display
list and element geometry agree with the pinned tip; focus and the
collapsed selection remain unchanged.

Both pinned probes and 15 focused native handles, caret, and overlay
checks passed. This authored case adds no registration credit.

### No stale handle frame when perspective changes

The extended pinned range probe switches the projection through
0.01 → 0 → −0.01 → 0.01. After just one pump for each change,
the same mounted handles follow the new tips. The native wgpu
readback found that the handle data updated immediately but the
artwork still showed the previous frame's geometry. In particular,
removing perspective left old red pixels visible near the glyph
instead of drawing that frame's new marker.

The runtime now refreshes the editor's zero-sized overlay slot
before semantics and paint when that slot's revision changes
after layout. It does not rerun the main layout pass. Required
Vulkan/wgpu readback verifies both custom markers on each first
frame, with the same mounted handles and primary focus. It checks
every fully covered and fully uncovered pixel, excluding the
fractional antialiasing band. This is native custom-artwork
coverage, not equivalence with Flutter's handle artwork.

The overlay slot is isolated as a layout boundary so rebuilding
its markers does not make the editor's private scroll metrics
look stale. Both pinned cases, 40 focused native editor/overlay
cases, and all 12 structural performance contracts passed.
