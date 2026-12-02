# Stateful build scope and lifecycle hooks

All four originals in `widgets/build_scope_test.dart` and both in
`widgets/async_lifecycle_test.dart` passed on pinned Flutter 3.50.0.

- **BuildScope :134:** the same visible mount/flip sequence checks build
  counts 0 → 1 → 2 → 2 → 3 → 3 → 3. A native build that calls its own
  setter was building again on a quiet frame (4, not 3). Its synchronous
  callback now runs without requeuing that same builder while it is active.
  A pinned supplemental widget test confirms a self-update from width 4
  to 8 is visible during the build, no second build is scheduled, and a
  later external update to 12 is still delivered exactly once. This is a
  partial pairing because Dart's separate initState/didUpdateWidget hooks
  are not part of the native functional builder API.
- **BuildScope :161:** a child calling its mounted parent's empty setter
  during build is rejected in Flutter. Incular currently accepts the
  request, executes the closure once and rebuilds the parent. The native
  test prevents incidental repetition and checks that the parent actually
  rebuilds. This is an open paired difference, not addressed by suppressing
  redundant *self* notifications. Legal descendant updates in existing box
  and sliver builder GlobalKey handoffs still work.
- **BuildScope :167:** partial. Rust setters already reject late calls
  after their owner detaches, including delayed closures that would mutate
  state, but there is no app-overridable StatefulBuilder destructor
  matching the original Dart self-mutation during `dispose()`.
- **BuildScope :179:** with both outer and inner states dirty, two
  globally keyed branches swap ancestor/descendant depth before the next
  layout. Both real build stamps change, both element/render identities
  remain intact, and neither branch retains a stale parent direction.
  The native exact nested scenario passes without a production change.
- **Async lifecycle :55 and :66:** both Dart hooks reject a returned
  Future at runtime. Standalone Rust controls compiled against the actual
  widget crate for a synchronous mount observer and synchronous setter.
  Substituting an async block was rejected in both cases by the unit return
  contract. These are partial comparisons, since a mount observer and a
  state setter do not expose the exact Dart virtual hooks.

Fourteen focused native lifecycle, retained layout, inherited state, and
GlobalKey handoff tests passed after the fix.

## Explicit duplicate scheduling and lifecycle boundaries

Five unchanged `widgets/framework_test.dart` originals passed. For
:2089 Flutter rejects calling its low-level BuildOwner entry point on
an element already in the dirty list. Incular's public explicit update
queue deliberately coalesces instead. The mounted native control
submits two actual text descriptors to the same element and verifies
one insertion, one deduplication, one actual rebuild, and only the
latest text becoming visible and accessible. The element and render
remain the originals. This registration is a paired difference.

:2005 and :2052 remain reference-only. Built-in deferred layout
builders and global-key moves are covered elsewhere, but they are
not a public user-created BuildScope with a manually flushable dirty
list. :2109 and :2130 remain reference-only because native mounted
values do not expose Flutter's separate throwing deactivate/activate
virtual hooks. Disposal failure is a different registration and
already has a native retained-state comparison.

All nine selected native state and retained layout checks passed.
