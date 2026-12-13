# SliverLayoutBuilder viewport geometry and hit routing

Pinned Flutter 3.50.0 `ab2912035e`; unchanged Incular production `c647cb85`.

All five original registrations pass on Flutter. Rust's
no-MediaQuery-read handler stays at one call (:415).
Transformed positions (:538) match before and after the
original 100-pixel programmatic jump, including with
exactly viewport-height content. All padded, scrolled,
outside-viewport and no-content click probes (:587)
match the original routing. The Rust objects are public
box-adapter equivalents and PointerWithMetadata drives
the actual Runtime input path.

The upgraded paired checks record actual mounted sliver geometry rather
than approximating it with boxes. At :53 consecutive builders receive
(800,600) then (800,594) and return the original empty asymmetric
SliverPadding instances. Each child's complete geometry equals its
builder's, scroll extents are 6 and 20, and the following box starts at 26.

At :151 a real nested SliverToBoxAdapter keeps the same stateful child.
It stays 800 pixels wide as its height grows from 20 to 200 to 900.
The mounted builder reports scroll extents 20/200/900, paint extents
20/200/600, and maximum scroll positions 0/0/300. Both unchanged
originals and all 14 native `flutter350_sliver_layoutbuilder_parity`
checks passed.
