# Manual overlay target selection and clipping

The unchanged Flutter 3.50.0 :1554 case passes. A supplemental
comparison changes a live popup from the nearest 100×100 overlay
to the 240×240 root. Flutter's actual raster swaps the only marked
pixel between (145,85) and (215,85). Incular's mounted WGPU readback
does the same at device pixel ratios 1 and 2. The popup stays
mounted; its old position stops accepting input on that frame,
and the new position accepts it. The runtime does not expose
Flutter's physical RenderTheater ancestry, so :1554 is partial.

A second Flutter reference keeps the popup's own stack unclipped
and selects the manual overlay's clip explicitly. A colored
rectangle straddles the host boundary (samples x95 and x105);
HardEdge clips the outside sample, None shows it, and restoring
HardEdge clips it again. Before the native fix, the outside
sample was opaque even with HardEdge, at both device pixel ratios.

The in-view popup now carries its selected host's clip inside
its own retained partition. Declaration clips remain independent
of the chosen host. This comparison does not claim equivalent
ordering against every unrelated OverlayEntry or equivalence of
all ancestor effects.
