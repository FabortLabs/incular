# RenderBaseline signed placement and real metrics

Both selected pinned registrations in `rendering/baseline_test.dart`
passed. The retained equivalent of `:13` keeps a 100×100 child
and updates the requested baseline through [0,25,90,100,110].
For each state it checks the parent's exact height and the child's
horizontal and vertical offsets. The child offsets are
[-100,-75,-10,0,10] vertically; before the fix Incular clamped
the first three to zero and grew the wrapper to 100px.

The bottom edge of a baselineless child positions it but is not
an actual baseline to pass to an ancestor. An authored pinned
probe accepts a negative target for a real text baseline, then
retains the wrapper while replacing the text with a plain 100px
box. The plain box moves to -105px, the wrapper height becomes
zero, and no real baseline remains. The Rust fixture checks the
same retained geometry, plus the directly reported actual
alphabetic metric.

The `:56` retained equivalent uses an opt-in custom layout delegate
with distinct local baselines at 50px and 60px, as in the pinned RenderBox
fixture. An alphabetic target of 1px produces 1px alphabetic and 11px
ideographic dry metrics, and switching the positioning policy yields -9px
and 1px. Querying one policy cannot overwrite the other or run live layout.
The same mounted render object clears both metrics after relayout, without
substituting one for a missing policy. Ordinary paragraph metrics are unchanged.

A separate authored pinned probe checks a one-child Row: a centered Row
measures 50px/60px dry; an ideographic baseline-aligned Row uses 60px
for both dry queries, while wet placement continues to honor each requested
type. The native regressions check both wet and dry results; this authored
probe does not add an upstream registration. The six focused native
binaries passed 32 tests in total.

An authored shifted-box probe and native replay nest 10px top and
20px bottom padding in a centered, 1.5×-height Align. The child is
placed at 42.5px, and both dry and actual metrics are 92.5px and
102.5px. Removing either policy through relayout leaves the other
unchanged; the same child remains mounted. Before this fix, the
native wet ideographic query incorrectly reported 92.5px. This
probe is separate from the upstream registration count.

The existing LayoutBuilder boundary cases now use a real text
baseline instead of relying on a synthetic baseline from a
baselineless wrapper. They still verify direct, generated, and
cleared placement, including the pinned 160px generated case.
The nested Flex and IndexedStack baseline regressions also pass.

The neighboring loose OverflowBox default case is a separate
existing failure: Incular shrink-wraps instead of filling.
