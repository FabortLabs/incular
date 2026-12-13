# Root overlay selection at a view boundary

The unchanged `widgets/overlay_portal_test.dart:1793` passed.
The authored Flutter probe also checks an explicit LookupBoundary:
without a boundary the root portal uses the outer overlay's
padding, viewInsets and viewPadding. Inside a boundary it instead
uses the inner overlay's values, while the declaration's size and
RTL direction stay unchanged.

The native baseline still selected the outer host: 10 pixels of
padding, 30 of bottom viewInsets, and 50 of viewPadding rather
than the expected 20, 45 and 70. The retained host lookup now
stops at the nearest LookupBoundary and rejects a host owned
by a different View. The unbounded control still reads the
outer host. The fixture tests both a LookupBoundary and a
distinct mounted View.

A second mounted check uses an actual ViewAnchor and its
AuxiliaryViewHost request with a distinct side Runtime. The popup
is found, sized and painted only in that view's retained tree.
When the side host supplies its safe insets directly, the overlay
must use those values even without an explicit MediaQuery: the
first native run supplied 17 pixels but read zero. The new
fallback keeps native view metrics without replacing explicit
MediaQuery aspects. The main view never owns the side popup.

All 32 focused native portal tests passed. The side-view check
runs through the public host boundary with separate retained
trees, not an OS window activation test or Flutter's private
RenderTheater type.
