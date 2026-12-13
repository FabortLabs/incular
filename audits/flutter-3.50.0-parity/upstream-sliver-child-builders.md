# Sliver child building, failure, and pointer routing

The five selected pinned `widgets/slivers_test.dart` registrations
passed. The native evidence is in
`incular-widgets --test flutter350_sliver_child_builders`.

- :629: a throwing delegate reports the original failure once
  and returns the scoped error widget rather than treating it as
  the end of the list. An RAII scope restores the preceding error
  factory, so the next failure uses the framework fallback.
- :1013: the first child has zero extent. A real high-speed fling
  into bouncing overscroll then settles exactly at zero without
  hitting a zero-correction loop or losing either text row.
- :1128, :1163 and :1198: the two identical plain-builder registrations
  and the separated registration route actual taps to the first and
  second handler independently. The separator creates no cross-target
  gesture.

## Static, fixed, and separated constructors

The five additional pinned registrations passed.

- :1234: the two-item sliver has one separator; the two item
  nodes have indices 0 and 1, while the separator is unindexed.
- :1254, :1292 and :1327: the static natural list, fixed builder,
  and static fixed list route real taps to the intended rows.
  Both fixed forms also place each row on its 100 px boundary.
- :1366: the custom-grid builder's two actual tile centers route
  independently, using the same native geometry test as :1034.

## Variable rows expanding behind the viewport

The pinned :496 original and supplemental `sliver_variable_reflow_test.dart`
drive the same 30-row sliver from alternating 96 and 0 logical-pixel
rows to uniform 96-pixel rows. The mounted Rust test compares the full
visible row sequence and the measured scroll range on all eight frames.
The scroll positions are exactly 0, 750, 750, 500, 346, 288, 230, and 0.
The final maximum is 2,280 pixels. The first estimated maximum matches
within 0.001 pixels (native f32 versus Flutter double).

Previously the viewport could shift from 750 to 942 during the rebuild
and subsequently show the wrong rows. A compatible lazy list now retains
the first laid-out row's physical origin when collapsed rows may have
changed. It measures each newly exposed predecessor before trusting its
extent and explicitly corrects the position when a predecessor would
land before zero. The viewport does not also anchor the same list using
its ordinary measurement fallback. This now pairs every original
registration in `widgets/slivers_test.dart`.
