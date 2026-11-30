# Manual overlay target selection and clipping

The unchanged Flutter 3.50.0 :1554 case passes. A supplemental
comparison changes a live popup from the nearest 100×100 overlay
to the 240×240 root. Flutter's actual raster swaps the only marked
pixel between (145,85) and (215,85). Incular's mounted WGPU readback
does the same at device pixel ratios 1 and 2. The popup stays
mounted; its old position stops accepting input on that frame,
and the new position accepts it. A retained compositor test now
reproduces the missing ancestry assertion: the same open popup
starts within all three manual overlay paint ancestors, then is
present only within the root. Its LayoutBuilder runs once per state
while the nearest overlay's ordinary entry remains at one layout.

A second Flutter reference keeps the popup's own stack unclipped
and selects the manual overlay's clip explicitly. A colored
rectangle straddles the host boundary (samples x95 and x105);
HardEdge clips the outside sample, None shows it, and restoring
HardEdge clips it again. Before the native fix, the outside
sample was opaque even with HardEdge, at both device pixel ratios.

The popup links its retained paint layer to the selected manual
overlay's own stack, after its declaring entry, instead of lifting
above the entire view. The target host's real clip stays in the
compositor ancestry; clips around the declaration do not move
with it. The ordinary element tree and portal state remain retained.

An additional authored Flutter and native WGPU comparison places a
cyan entry above the magenta popup's declaring entry. Previously,
the native overlap pixel was magenta at both device pixel ratios.
The cyan entry now owns that pixel and its pointer hit. Calling
show again does not cross the unrelated entry; removing it exposes
the magenta pixel and that popup's hit on the same frame. The three
native WGPU tests cover clipping, root retargeting and entry ordering;
the supplemental references add no upstream coverage credit.


The unchanged :1661 and :1720 registrations and corresponding native
mounted layer-tree tests also pass. Replacing the nearest manual
overlay transfers the popup to a distinct active compositor owner,
while the keyed declaration survives. Inserting a new outer overlay
keeps the original and intermediate hosts active but removes the
root-selected popup from both of their actual compositor subtrees.
These are scene-graph assertions, not conclusions from matching sizes
or a public constructor name.
