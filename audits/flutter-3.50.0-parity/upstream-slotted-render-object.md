# Slotted render objects

All five original `widgets/slotted_render_object_widget_test.dart`
registrations passed on pinned Flutter.

Native slotted layout gives the delegate typed names for present children
and their measured sizes. The parent can size itself from the children.
It does not insert per-slot widget shells. Explicit keys follow their
children across named and nullable slots, while children without
explicit keys stay with their slots even as populated slots disappear.

- :15: The native diagonal fixture mounts and resizes both children,
  lays out at 190 × 220, then 310 × 420, then 320 × 430, and checks the
  exact child bounds and ordered paint colors at each step. Replacing
  one key replaces that child only. Removing both children reaches
  zero size with no paint, and removal retires the slotted element.
- :114: The same keyed elements and render objects survive the two
  swaps, including the nullable slot, and surviving identity persists
  after the other two are removed. The nullable child still lays out
  but does not paint until moved into a painted slot.
- :169: Three siblings cannot claim the same explicit key even when
  assigned different slots. Native reports the key and slotted parent
  via its structured duplicate-key error, not Flutter's formatted
  render-object descriptions for all three claimants. Paired difference.
- :107 and :196 are paired diagnostic differences. Native slot
  labels are explicit functions with a Rust Debug fallback instead of
  Dart enum or identity formatting. The real mounted diagnostic tree
  reports named topLeft and bottomRight child edges in order, their
  measured sizes and offsets, and the sized parent. Incular does not
  reproduce the Dart creator chain or hash formatting.

The additional native control changes paint membership without changing
the mounted child list, verifies that paint and hit testing agree at
an overlap, and verifies that removing the unnamed slot does not
replace the retained unkeyed named child. It adds no registration credit.

All 14 focused native slotted, custom-layout and Flow tests passed.

The diagnostic label function stays off the build, layout and paint path;
it runs only when the actual mounted diagnostic node is requested.
The named slots appear in both the serialized tree and readable output.
All 12 focused slotted, element-diagnostics and parent-data tests passed
after adding these diagnostics.
