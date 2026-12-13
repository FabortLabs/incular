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
- **BuildScope :161:** Flutter rejects the build request when a child
  calls its mounted parent's setter during build. Incular originally
  accepted it and rebuilt the parent. See the [mounted invalidation
  boundary](#mounted-invalidation-boundary) for the repair and remaining
  error-delivery difference.
- **BuildScope :167:** a real native unmount callback cannot use the
  retiring owner's setter, while the unchanged Flutter original reports
  a framework exception during the widget's own dispose. This is a
  paired difference: Rust returns `Unmounted` without running the
  closure and uses a retained mount observer, not a Dart State destructor.
  See [updates from disposal callbacks](#updates-from-disposal-callbacks).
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

:2005 and :2052 are compared below against the native automatic layout
scheduler. :2109 and :2130 are compared separately in
[retained attachment callbacks](#retained-attachment-callbacks).
Disposal failure is a different registration with its own comparison.

All nine selected native state and retained layout checks passed.

## Custom element hooks and dirty-descendant retirement

Four unchanged pinned `widgets/framework_test.dart` fixtures passed:
:1308, :1329, :1484 and :1653. The native StatefulBuilder test wraps
only the real build callback with a scoped decorator. On both first
mount and an inherited update, the dependency callback runs outside the
decorator, followed by the decorated build. The same element survives
and the decoration flag is cleared on exit. Native closure composition
matches the callback boundary without Dart's StatefulElement override.

The native Runtime also queues a build on an actual mounted descendant,
removes that descendant before the next frame, and never executes its
retired build. Its stale setter rejects another turn and the tree
invariants remain valid. This is partial evidence for :1653: Rust does
not let a public custom Element omit visitChildren, so the malformed
Dart subclass error itself has no direct comparison.

:1308 and :1329 stay reference-only. Native widget descriptors have
retained render proxies and do not permit attaching Flutter's deliberate
renderless custom element under a render-object owner. Empty native box
widgets are not evidence for that failure. The three focused native
build-context and four StatefulBuilder tests passed.

### An invalidation error does not undo a state closure

The unchanged :161 registration and the authored pinned
`build_scope_parent_setter_test.dart` passed. The latter distinguishes
the two effects of the parent setter. Its closure runs once and changes
the captured value, then Flutter rejects the ancestor's invalidation.
The already built label stays at the old value through an idle frame.
An ordinary update after build is still accepted and the parent rebuilds
exactly once. The earlier Incular comparison accepted the
invalidation. Matching the diagnostic must not suppress or repeat the
already run closure.

### Mounted invalidation boundary

During a debug mounted callback, the retained setter now checks its
actual tree and current parent edges. The state closure runs once,
then an ancestor or sibling receives `StateSetterError::DuringBuild`
without an invalidation. The measured parent's existing width remains
4 even after an idle frame although its captured value changed to 8.
A subsequent external update publishes width 12 once. A different
tree is independent; a carried GlobalKey setter follows its new
ancestry; a disposed setter still runs no user code.

The legal descendant control initially exposed a separate same-frame
difference. The update was accepted, but native still laid out the
old width 4. StatefulBuilder now flushes its build dependency changes
after reconciliation, before the layout cache can reuse the old size.
Both implementations show width 8 in the same frame. Neither queues
an extra self-build. All three authored pinned probes and twenty
focused native tests passed, including the existing box and sliver
GlobalKey handoffs and forced rebuild cases.

The exact :161 remains a paired mismatch on error delivery: Flutter
throws through its widget error hook, while Rust exposes a typed
return and leaves the caller in control of reporting. Rebuild and
closure behavior match. This is not a claim of an equivalent
user-created Dart BuildScope or every layout callback surface.

### Same-frame updates from ordinary box builders

The authored pinned Builder and box LayoutBuilder controls both return
the identical retained child descriptor. Their setter changes the box
from 4 to 8 in that frame. The measured ordinary Incular Builder initially
left width 4, even though its descendant's setter returned success.

The build phase now drains queued dependency changes only for live
descendants of the actual builder after reconciliation. It uses the same
retained dependency tracker as the normal frame. Work for a sibling
published by a Rust reactive source remains queued, and paints on the
next normal frame rather than being flushed by the unrelated branch.
Direct parent/sibling setter rejection and keyed handoff checks remain
unchanged. The separately scoped inherited-model path continues to
apply its existing notification policy. These authored controls do not
add original-registration credit.

All five pinned authored probes and 45 focused native reactivity,
layout-context, inherited-scope and keyed-handoff checks passed.


### Updates from disposal callbacks

The authored pinned case removes a child while keeping its stateful
parent mounted. The child's disposal callback mutates its parent's
captured width from 4 to 8, but Flutter rejects scheduling a rebuild
while the tree is locked. The real measured width stays 4 through an
idle frame. An ordinary later setter call publishes 12 exactly once.

Before the fix the equivalent native retained-unmount callback got
`Ok(())`. In debug builds, disposal now locks invalidation on that
tree while the retained callback runs, returning `DuringDisposal`
without discarding or rerunning the application closure. The same
measured element stays at 4 until the legal update to 12. The lock
has no release-build cost. A separately removed owner returns
`Unmounted` without attempting the state mutation. The unchanged
:167 original, authored Flutter case and 16 focused native tests passed.
The authored case does not add an upstream registration.

## Independent dirty queues and keyed layout handoff

The unchanged Flutter :2005 and :2052 originals passed. In :2005,
the ordinary root rebuild drains normally; work queued inside a
user-created BuildScope stays dirty until that owner is explicitly
flushed. The mounted Incular comparison requests each of root,
layout scope, and descendant in turn. Each normal frame runs exactly
the one requested builder. The unrelated builders do not rerun;
the selected descendant publishes its new 18 px width and preserves
its element identity. The subsequent idle frame runs none.

In :2052, a dirty keyed child moves under the custom Flutter build
scope and remains dirty after the ordinary pump. In Incular,
the mounted layout owner runs first, then the same keyed child
consumes its pending update exactly once in that frame. The new
24 px width is visible in the destination with the original render,
element, and live setter. No stale work follows on another frame.

These are two paired scheduling differences, not equivalence with
a user-created, manually flushed Dart BuildScope. Both originals
and seven focused native layout-scope and keyed-reconciliation
cases passed.

## Retained attachment callbacks

The authored `retained_activation_order_test.dart` compares two real
retained stateful widgets in a moving keyed subtree. Pinned Flutter and
Incular both deactivate the parent and then the child, activate them in
the same order, and only then rebuild them. Initial mount and unchanged
parent updates do not run attachment callbacks. Two successive moves
preserve the original state; final removal only deactivates. The
Incular callbacks take a borrowed live value; ancestor lookups still
belong in the succeeding build.

Both unchanged `framework_test.dart` originals (:2109 and :2130) passed.
In Flutter, a throwing hook can leave its child inactive but not
defunct. In Incular, each callback reports one framework error and
reconciliation still finishes: final removal releases the original
child and a move lays out the same child under its new parent. Idle
frames do not deliver the error again. These are two paired mismatches
for recovery, not a reason to reproduce the deliberately leaked state.
The authored ordering probe adds no original-registration credit.
