# Explicit View identity, lookup, and duplicate claims

Five original registrations passed on Flutter 3.50.0 in
`packages/flutter/test/widgets/view_test.dart` (:78, :122, :143,
:147, :170). This slice addresses the ownership check at :122.

Flutter's `View` installs a privately keyed render root. Two descriptors
that reuse one `FlutterView` object claim the same root key, and the
framework diagnoses the duplicate. Incular previously mounted both
explicit descriptors for one `ViewController`, at initial mount and
after an update. The native fixture stably reproduces both paths.
The internal root is now keyed by controller allocation identity, not
by a numeric ViewId or by a caller's optional outer key. Two separately
owned controller objects can still have the same numeric ID with
different metrics when used in these widget-tree fixtures. This is not
a promise that a host will allow duplicate native window IDs.

The native duplicate check deliberately uses a real retained tree with
two descriptors, rather than a mock registry. It verifies that a failed
update leaves the original render and child intact, that removing the
old view frees the claim, and that the same controller can be used
again. It does not establish Dart's private ViewCollection element or
the exact Flutter assertion message.

The adjacent cases are tracked separately. Incular now has a
[declarative root ViewCollection](upstream-view-tree-shape.md#a-root-view-collection-owns-independent-windows),
but not the widget lookup for Flutter's parent PipelineOwner.
ViewAnchor's independent host lifecycle is tested elsewhere, and
does not establish Flutter's local component visitation or layout
ordering.

Moving a live view to a new parent also preserves its child element and
render object. A later metrics update still reaches the retained media
query consumer. The four dedicated tests, 36 app-shell checks, four
global-object-key checks, and four view-anchor lifecycle checks passed.
One separate lookup-boundary reparent regression also surfaced in a
fixture that contains no View; it is tracked separately.
