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
