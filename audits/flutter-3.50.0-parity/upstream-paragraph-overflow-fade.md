# Retained paragraph overflow and fade

The exact pinned `rendering/paragraph_test.dart:269` registration
passed. Incular applies every change to the same retained text,
at the 50 px limit in the original and with the pinned FlutterTest
font. The uncapped no-wrap Clip mode keeps both hard lines even
when the second line is wider than the box. A bounded Ellipsis
with maxLines still wraps before truncating, regardless of softWrap.
Uncapped Ellipsis instead stops at the first overwide hard line.
The resulting heights match the full clip and ellipsis matrix.

Fade now uses a real retained shader mask, rather than quietly
using clipping alone. The mask exists only when there is visual
overflow, and disappears when switching to Ellipsis or when the
complete paragraph fits. Native controls inspect the flattened
display list: a 10 px horizontal fade ends on the physical
trailing edge for LTR and RTL; a 30 px tall, three-line paragraph
fades over its last 5 px. The layer encloses actual glyph runs,
shadows when relevant, and retained inline widget draws.

The exact :1106 selection test also passed in Flutter. Native
records the selected range below and outside the fade mask,
even when inline content is inside it. Below, both the real
handle widgets and the fragment-level link operations are
compared. These are retained scene assertions, not an Incular
window screenshot or pixel golden.

All 42 focused native paragraph, inline span, shader, and text
shadow tests passed with the pinned font fixture.

## Fit and clipping under live constraints

The pinned authored `paragraph_live_clipping_test.dart` uses the same
retained RichText and actual inline colored box as the parent height
changes from 40 to 8 logical px and back. A fitting ordinary Clip
paragraph adds no clip. At 8 px, both Clip and Ellipsis clip to their
real bounds; Visible deliberately allows overflow. The test observes
the inline draw itself, rather than merely checking the clip setting.

Previously the Clip option always clipped the glyph picture, even
when the paragraph fit, but did not clip its independently retained
inline children. Ellipsis omitted a needed clip when the parent cut
through a retained line. The native compositor now attaches a single
clip around both glyph and inline layers only while overflow requires
it. Active Fade continues to isolate glyphs and inline content in the
mask, with the selection highlight outside the mask. Retained renderer
identity, live clip toggling, actual glyph and inline draws, selection
ordering, and text shadows passed across 34 focused native tests.
The authored fixture does not add an upstream registration.

## Mounted selection handles above faded text

Re-ran the exact :1106 Flutter case from the `Selection` group.
A native mounted SelectableRegion now also selects the original
four-line paragraph with maxLines three at the same 100 px width.
It verifies the actual painted highlight is below the mask, glyphs
are inside it, and both independently rendered handle widgets are
above it at the first and last rendered caret endpoints. The fixture
checks the transformed rectangle drawn for each handle, not merely
its existence in the widget tree. All 17 focused region tests passed.

## Fragment-level link publication

The raw :1106 API now pairs as well. A mounted selectable fragment
can attach independent start and end LayerLinks. Its actual retained
child sequence is the selection picture, masked glyphs, and then
two LeaderLayers in link order. These layers do not add decoration.
The pinned authored `paragraph_fragment_handle_links_test.dart`
and the native regression both see (0, 14) and (14, 42) for the
two links of the original three-visible-line fixture. Clearing
selection drops their placements; selecting again republishes them;
replacing the source retires the original fragment's bindings.
A separate native inline-span control moves between two fragments
without publishing unselected or explicitly unbound endpoints.

The optional bindings are packed with the other rich-paragraph
state, preserving the existing render-state size budget.

### Span replacement and handle lifetime

A pinned authored control changed only one explicit span's font size
from 14 to 20, keeping the same characters and retained paragraph.
Flutter retires its old selectable fragment and unlinks both handles;
selecting the replacement fragment does not revive them. Native used
to keep both links because its cleanup only compared the flattened
string. It now compares the source runs' layout-affecting properties
as well. A color-only change and a parent width relayout retain the
links in both engines. Native passed 29 focused paragraph tests after
the fix. This is an authored regression, not a new registration.

### Overlapping inline content paints above the text

The pinned authored `paragraph_inline_paint_order_test.dart`
mounts an inline painter 14 px after the first glyph, then draws
its marker 14 px back into that glyph. Flutter records the paragraph
first and the overlapping painter after it, both in Clip and Fade.
Incular had assembled these two retained pictures in reverse order.
It now retains the same paint order as Flutter while keeping both
draws inside an active mask. Selection retains its pre-text placement;
Banner still paints above its child. The one direct native regression,
29 paragraph checks and four text-shadow checks passed.

### Registrar changes and retained paragraphs

Flutter retires the old selectable fragment and registers a new one
when the registrar changes, without remounting the RenderParagraph.
The authored probe checks that its old links are gone after the
paragraph repaints, and selecting the new fragment never publishes
them again. Incular now associates the binding with its actual
selection boundary and controller; swapping them clears the old
controller and prevents stale links from following the retained node.
A separate native control moves a keyed paragraph between two live
regions while preserving its element and render IDs. Its old links
remain detached after selecting in the new region. Three pinned
authored probes and all 31 focused native paragraph checks passed.
