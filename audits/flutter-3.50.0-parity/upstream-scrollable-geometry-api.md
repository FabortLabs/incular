# Pinned Flutter Scrollable geometry APIs

All four selected `widgets/scrollable_test.dart` originals passed.
The native target is `incular-widgets --test flutter350_scrollable_geometry_api`.

- :1010: a reveal inside either of two pages preserves the current
  page, and offstage pages and cells are not mounted. Incular used to
  align the nested target cell at the outer pager, causing a jump to
  page 0.5 instead of leaving page 0 alone. A PagePosition now aligns
  the enclosing page object, while ordinary nested viewports still
  align the original target. Ten existing reveal regressions pass.
- :1478: a retained Scrollable swaps a real Viewport to a plain
  semantics child and back. The synthetic two-pane semantics tag
  disappears and returns; the text label is never duplicated or lost.
- :1522: the public position displacement is derived from actual pixels
  and the installed physical axis direction. The native test uses
  200 px pointer input for all four directions, including reverse and
  two RTL combinations.
- :1546: the styled position's physics retain AlwaysScrollable, the
  ambient platform boundary, and range maintenance. Android clamps
  exactly at zero while iOS and macOS permit the same -200 px pull.
  Previously Always/Never were treated as fully explicit clamping
  policies when installed; explicit clamping or bouncing constructors
  continue to override the host. The Dart getter enumerates concrete
  parent runtime types. Native physics are a flattened Rust value with
  no runtime-class chain, so this registration is a paired API-shape
  mismatch despite the corrected resolved behavior.
