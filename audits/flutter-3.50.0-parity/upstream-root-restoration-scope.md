# Root restoration scope availability

All eight original registrations in `widgets/root_restoration_scope_test.dart`
passed against pinned Flutter. Twenty-three focused native widget checks
passed across `flutter350_restoration_scope_widgets` and
`flutter350_scrollable_restoration`.

A root with a pending fallback does not mount its child at all. On initial
resolution the first child build reads the supplied saved value (42 in the
test), without first building an empty state. A synchronous root mounts on
the first layout. A null ID does not subscribe to the fallback, and changing
from null to a pending ID preserves the already mounted child. Root
replacement finds 22 rather than the 42 saved under the previous backend.
A ready null root disables restoration and keeps the same descendant.
A globally keyed root can move out of and back into an ambient scope; it only
subscribes to the fallback while outside and retains the same child element.

- :114, :263 and :350 match the mounted behavior for null IDs, replacing a
  ready root and turning a ready root off.
- :24, :89 and :172 are partial on the serialized ownership side. Native
  scope locations do not automatically publish metadata for an empty
  child, or dispose former locations when moving across root stores.
- :54 and :314 are partial. The child is blank while first resolution
  is pending, but the widget does not yet hold the host's first-frame
  presentation gate. The reactive fallback is supplied by an embedder;
  it does not subscribe to Flutter's platform restoration channel.
