# Declarative Navigator during in-flight page transitions

The unchanged Flutter registrations in `widgets/navigator_test.dart`
at :320, :357, :432, :4760, and :4800 passed. The native ports use a
real mounted RouteOutlet driven by a controlled clock, keyed pages,
live animations, semantic visibility, retained route identity, and
tree validation at each frame.

A batch of three pages can be removed or replaced 150 microseconds
into its incomplete top transition. The original root survives with
its route identity; the old batch fully unmounts, and only the
expected root or last replacement is visible. The 100 ms push/pop
sequence can also replace the whole history after popping an
incomplete push. A page can reenter with the same declarative key
but a new route lifetime before the previous lifetime stops exiting;
only one copy is left visible. Reapplying a root-only page list
while an exit is pending preserves the existing root and retires
the old page. All five focused cases passed without a change to
production navigation code.
