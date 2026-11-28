# Expanding and shrink-wrapping viewport directions

The pinned `rendering/slivers_test.dart` originals ran in selected
groups. The native retained runtime builds five real SliverToBoxAdapter
children under Viewport or ShrinkWrappingViewport. For all four
directions, every child keeps the reference 400 logical-pixel main
extent and the full cross extent. At offsets 0, 200, 600 and 900,
the mounted boxes keep their exact projected positions, including
offscreen boxes. A real tap at the final reference point always
targets the third child.

The expanding up and left cases (213 and 358) and all four
shrink-wrapping direction cases (427, 486, 540 and 594) are paired.
The expanding down case (56) additionally asserts a large Dart
render diagnostics string; it is partial. The expanding right case
(274) also inspects the adapter-level paint transform, distinct from
the mounted box's position; it is partial until that view is compared.

Under the same loosened 800×600 centered constraint as pinned :648
and :668, a leftward shrink-wrap with one 400-wide child measures
400×600; a rightward one with 300 and 150-wide children measures
450×600. Both use the original 200 starting scroll request. The
empty shrink-wrapping diagnostic case ran only on Flutter. All nine
focused native tests passed.
