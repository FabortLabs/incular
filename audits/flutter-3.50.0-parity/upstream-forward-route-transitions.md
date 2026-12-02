# Overlapping forward and reverse route transitions

Both pinned widgets/page_forward_transitions_test.dart cases passed
with the exact SDK. For :60, mounted native pages switched their
primary and secondary markers at the same 22 observed points.
The first forward frame mounts the new route offstage so it does not
paint. An overlapping forward push follows the departing train through
crossover, keeps the returning page visible, and removes that page
when a completed opaque route covers it with maintainState=false.
The comparison checks both mounted identities and actual paint output.

For :210, PageRouteBuilder now mounts a transparent, nondismissible
barrier by default and can put a colored barrier on an opaque page.
The first frame mounts both barriers with no yellow ink; the lower
barrier drops out when the incoming page completes. The colored barrier
has alpha 174 at 60 of 150 ms on the default eased curve and reaches
opaque yellow. Native nullable color is represented by no paint, not
a transparent paint command. The plain native Route constructor still
has no implicit barrier, and Popup remains non-opaque.

The pinned authored transparent_page_barrier_reference_test.dart
and its native pair confirm that a transparent barrier blocks real
taps and accessibility from the lower page while that page still
paints. Neither tapping outside the incoming content nor omitting
barrier color dismisses the default page. Two earlier visual control
fixtures now inspect actual colored paint instead of using
accessibility labels as a proxy for pixels.

Eighty-seven selected native checks passed, including route focus,
reverse endpoints, Hero preparation, and dialog input.

## The original translucent PageRouteBuilder barrier

The unchanged `widgets/page_route_builder_test.dart:86` ran on the
pinned Flutter Linux tester. Native activates the bottom-right
control by a real tap, allows the route transition to complete, then
captures the actual retained scene on Vulkan/wgpu at the original
2400 × 1800 resolution.

The barrier is below the newly presented panel and above the old
page. Its bare pixel is RGBA [0, 0, 0, 138], and it dims the old
white text to [117, 117, 117, 255]. The new teal panel starts at
physical row 1350 exactly and all 1,080,000 panel pixels agree.
The paired input probe additionally confirms neither the empty
outside area nor the covered plus button changes the current route.
A programmatic pop removes it and reveals the home page.

The full frame matches 4,305,843 of 4,320,000 RGBA pixels. The
remaining 14,157 are in the debug ribbon (13,485, including its
shadow) and the old page glyph fringe (672), not the barrier
geometry or opacity. The registration remains a compared mismatch,
rather than claiming an exact original golden.

`replay-page-route-barrier-linux.sh` runs only this original, the
dependent authored input probe and the native capture. It copies the
original Flutter page and button helper unchanged and verifies the
pinned package roots when reusing a resolved project.

## Onstage visibility around a temporary overlay

The unchanged `widgets/page_transitions_test.dart:19` passed.
The native test uses a neutral named RouteRegistry and the shared
HeroControllerScope, not Material content or route styling.
Flutter's outer test app supplies that controller: the first
forward frame lays out the destination offstage for Hero
measurement even when neither page actually has a Hero.

The real paint list contains only Home initially and on the
first push frame, although Settings is already mounted.
At 16 ms both pages paint; once settled only Settings paints.
An immediate overlay adds its own paint without exposing Home,
and popping it reveals only Settings. Reversing the page pop
makes both paint, then leaves only Home and removes Settings.
The native can-pop and route identities track the same boundary.
No design-system visual behavior is counted.
