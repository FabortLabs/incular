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
450×600. Both use the original 200 starting scroll request.

## Empty raw viewports pass input through

The pinned no-child originals (:15 and :416) and the authored
`empty_raw_viewport_hit_test.dart` passed. The authored reference stacks
each raw viewport over an opaque tap target under 800×600 constraints.
Both before and after replacing the zero offset with a fixed 900 px
offset, that target receives the tap. The native fixture likewise
mounts both real viewport types, verifies the exact layout size,
replaces the controller, and dispatches touch down/up to the sibling.
Under loose constraints, the expanding viewport still measures
800×600; the shrink-wrapping viewport collapses only the main axis.

Before the fix, the native raw ShrinkWrappingViewport could intercept
an otherwise unclaimed point. It now defers to a child, like native
Viewport and both Flutter render viewports. Scrollable-level hit policies
are unchanged. Native tests covered all 11 cases in the viewport target.
The Dart render diagnostic strings and the fixed-position offset object
are distinct from native controller replacement and remain unpaired;
the two originals are partial.

## Adapter paint origins and diagnostic geometry

The four selected originals (:15, :56, :274 and :416) were rerun
unchanged and passed. The native `flutter350_render_viewport_geometry`
target observes each production SliverToBoxAdapter in a mounted raw
viewport. It calculates the actual adapter origin separately from the
box origin using the recorded local layout coordinate and local scroll.

- :274 is paired. Both sets of horizontal origins match at pixels 0,
  200, 600 and 900, and the exact hit at (150, 450) reaches box C.
- :56 stays partial. The native layout inputs, geometry, overflow,
  nonzero and empty remaining cache, exact child sizes and positions,
  and hit target match the values printed by the original Dart test.
  Dart class names, dirty and compositing flags, depth text and ordinary
  RenderObject output are a separate diagnostic contract.
- :15 and :416 stay partial. The existing empty raw viewport test
  verifies size policy, controller replacement and input pass-through;
  the Dart detached-tree description and fixed offset object have no
  direct native comparator.

Both new native viewport tests and the 13 shared-fixture persistent
header tests passed.
