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
