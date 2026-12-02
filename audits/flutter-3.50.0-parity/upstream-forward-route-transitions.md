# Overlapping forward and reverse route transitions

Both pinned widgets/page_forward_transitions_test.dart cases passed
with the exact SDK. For :60, mounted native pages switched their
primary and secondary markers at the same 22 observed points.
The first forward frame mounts the new route offstage so it does not
paint. An overlapping forward push follows the departing train through
crossover, keeps the returning page visible, and removes that page
when a completed opaque route covers it with maintainState=false.
The comparison checks both mounted identities and actual paint output.

For :210, an explicit native popup barrier starts without yellow ink,
paints alpha 174 at 60 of 150 ms on the default eased curve, then reaches
opaque yellow. The underlying page still paints because a native popup
is not an opaque page. Flutter allows the barrier directly on its opaque
page and mounts an implicit transparent one on the initial route; native
ordinary Page presentation currently has no such veil. This comparison
is a paired difference, not a parity claim for that route topology.

All 25 selected native checks passed.
