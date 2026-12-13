# Scrollable semantics after a rebuild or focus

The three selected `widgets/scrollable_test.dart` originals passed on
pinned Flutter 3.50. The semantics tests use the mounted native Runtime
and query the published semantic tree, not the widget descriptors.

- :1341: a 100-item list remains an implicit scroller when an ancestor
  toggles TickerMode off. Both implementations publish that flag after
  the update. Incular also preserves the synthetic pane ID and the
  scrollable extent; it does not need to reconstruct a Dart position.
- :1411: after a real editor autofocuses, its prefix and editable node
  remain the two direct children of the synthetic scrolling pane.
  Both have the two-pane viewport tag; the prefix also keeps its own
  child tag and the editor is flagged focused.

- :1798: Dart checks identical object identity even with a builder
  that returns an empty box. Incular retains the controller in that
  fixture, but it intentionally only attaches physics when an actual
  viewport is mounted. Once mounted, an unchanged value-form bouncing
  policy keeps the same controller revision and a linear drive moves
  from exactly 150 to 450 px across the rebuild. This is a paired
  mismatch for the empty position and runtime object-identity API.

Native targets: `incular-runtime --test flutter350_scrollable_semantics_lifecycle`
and `incular-widgets --test flutter350_scrollable_geometry_api`.
