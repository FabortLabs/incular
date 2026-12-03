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

- :24, :54 and :89 now also pair at the saved-store boundary. An
  ambient parent picks its own bucket without subscribing to the
  fallback. A pending root writes no bucket until resolution, and a
  synchronous fallback exposes it on the first frame. In all three
  cases the first mounted child sees the expected path and flushing
  the real runtime store persists the empty bucket on the correct
  backend without inserting a dummy value. A later idle frame
  requests no duplicate save.
- :114, :263, :314 and :350 match the mounted behavior for null IDs,
  replacing a ready root, first resolving to no data, and turning a
  ready root off.
- :172 remains partial. The same retained child can move across
  ambient and fallback stores, but Incular does not yet adopt or
  retire the old saved subtree automatically. Uniqueness and data
  transfer are separate from remembering an empty namespace.

Native runtime checks now verify the actual host delivery path: two pending
roots keep frame and accessibility delivery withheld, an early resolution
is laid out while the other remains pending, and the first delivered frame
includes the restored label rather than an empty build. A removed pending
widget releases its hold and its root subscription. The native input is
an embedder-provided notifier, not Flutter's platform restoration channel.
Eighteen focused checks across root widgets, first-frame deferral and
restoration frame boundaries passed after wiring the presentation gate.

The latest comparisons ran the three unchanged pinned tests and 15
focused native dirty-flush, startup-gate, and root-move tests. They
compare actual serialized bucket contents in the respective stores,
not interchangeability of Flutter engine and Incular snapshot bytes.
