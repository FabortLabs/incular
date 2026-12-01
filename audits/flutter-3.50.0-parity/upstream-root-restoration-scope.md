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

- :114, :263, :314 and :350 match the mounted behavior for null IDs,
  replacing a ready root, first resolving to no data, and turning a ready
  root off.
- :24, :89 and :172 are partial on the serialized ownership side. Native
  scope locations do not automatically publish metadata for an empty
  child, or dispose former locations when moving across root stores.
- :54 remains partial because native handling uses a supplied reactive
  store and does not automatically publish an empty child bucket as
  Flutter's platform restoration stack does.

Native runtime checks now verify the actual host delivery path: two pending
roots keep frame and accessibility delivery withheld, an early resolution
is laid out while the other remains pending, and the first delivered frame
includes the restored label rather than an empty build. A removed pending
widget releases its hold and its root subscription. The native input is
an embedder-provided notifier, not Flutter's platform restoration channel.
Eighteen focused checks across root widgets, first-frame deferral and
restoration frame boundaries passed after wiring the presentation gate.
