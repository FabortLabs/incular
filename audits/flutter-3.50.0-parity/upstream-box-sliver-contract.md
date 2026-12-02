# Box and sliver layout contracts

Both unchanged pinned `widgets/box_sliver_mismatch_test.dart` originals
passed. Flutter accepts the widget declarations and reports a runtime
FlutterError for four invalid parent-child pairings. The corresponding
Incular declarations fail before mounting:

- A raw SliverList cannot be the box child of DecoratedBox or Row,
  because it does not convert into a box Widget.
- A raw SizedBox cannot be a Viewport or SliverPadding child,
  because it does not implement the Sliver protocol.

Four focused doctests exercise those exact type errors. The positive
doctest compiles the same pieces with the explicit bridges in place:
SliverToBoxAdapter for a box in sliver layout, then a Viewport to
place that sliver in a box layout. Runtime diagnostics and compile-time
rejection are deliberately different, and both registrations are
recorded as compared differences.
