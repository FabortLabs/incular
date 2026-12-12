# LookupBoundary and retained inherited values

Reference: Flutter 3.50.0 (`ab2912035e160d9cad6306df307576da6128ebdb`),
`widgets/lookup_boundary_test.dart`. The exact eight registrations below
passed unchanged.

| Registrations | Retained Incular check |
| --- | --- |
| :14, :42, :66 | Normal inherited lookup goes through the boundary. An explicitly bounded dependent cannot reach a provider above it, can see a provider inside, and chooses the nearest inside provider over the same type outside. |
| :97 | A bounded dependency with an available scope sees value 1 then value 2 in two actual builder invocations. |
| :245, :275, :301 | Non-listening lookup compares actual retained scope identity, not just equal values. The ordinary lookup identifies the provider above the fence; the bounded lookup cannot see it. Below the fence, the two lookups identify the same inner scope, distinct from any outer provider. |
| :334 | A non-listening lookup does not cause a second builder invocation when its provider changes. |

Incular previously erased the entire inherited environment at a
LookupBoundary. It now limits opt-in queries and preserves ordinary
inheritance, including Directionality in directional painting. The old
hard isolation is still available as `Widget::environment_boundary`.
A dependent lookup subscribes to the boundary and to the visible provider,
not to a hidden provider outside it. A change above the fence does not
wake a consumer that requested only the bounded value.

The unchanged `widgets/view_test.dart:58` also pairs. A mounted child
cannot read its ancestor View through LookupBoundary and View::of reports
that the View exists but is hidden by the boundary, distinct from a missing
View. Overlay::maybe_of likewise sees an inside host but no host above the
fence. All 25 focused inheritance, decoration and View tests and the
focused mounted Overlay test passed.

Native replay:
```bash
cargo test --locked -j 1 -p incular-widgets --test flutter350_lookup_boundary \
  --test flutter350_container_decoration --test inherited_context_contracts \
  --test view_lookup -- --test-threads=1
cargo test --locked -j 1 -p incular-runtime --test flutter350_overlay_batch_insertion \
  lookup_boundary_hides_the_outer_overlay_but_not_a_nearer_host -- --test-threads=1
```

## Retained element traversal and widget search

Nine selected originals passed unchanged. Native checks walk the actual
mounted element graph and compare retained IDs, not a path built out of
test doubles.

- :462, :497, :531: ordinary search crosses the fence, bounded search
  stops there and can match the boundary itself. The closest matching
  node below the fence wins, and no matching ancestor yields None.
  The Dart fixture uses Container; the native graph uses real constrained
  boxes with distinct keys because an unconstrained Rust SizedBox can
  lower to its child without creating its own retained element.
- :1004: the five-node ordinary walk returns all five elements. Bounded
  walk includes the nearest fence but not ancestors beyond it, and a
  visitor returning false earlier stops immediately.
- :1072: the direct-child walk skips the first child because it is a
  boundary. It keeps its next sibling that merely contains a boundary
  and preserves the remaining sibling order.
- :1118, :1139, :1164, :1181: debug search distinguishes a hidden match
  from a visible one and from a genuinely missing match. The API is
  guarded by debug assertions, as in Flutter.

The focused native target and adjacent LayoutBuilder and View context
targets passed (23 tests). Lifecycle-specific dependency notifications
on reparenting remain a separate comparison.

## Mounted state and render object search

Seventeen more exact original registrations passed unchanged.

- :603, :630, :663 and :734, :761, :796: both nearest and root state
  selection honor the boundary. Without it the nearest search can
  reach the outer state and the root search selects the furthest
  matching state. A second inside state distinguishes nearest from
  root: the two bounded queries return different mounted states.
  The native test checks the actual application-state references for
  each hit and expects no state when nothing matches.
- :869, :896, :932: a matching Padding renderer is found above the
  boundary only by ordinary lookup. When two inside renderers match,
  the closer actual render ID is returned. Without any match, both
  searches return None.
- :1196, :1216, :1238, :1255 and :1272, :1292, :1315, :1333: the debug
  diagnostics separately exercise hidden, visible, and absent state
  and render objects. Finding a nearer inside match means the fence
  is not hiding the relevant object.

All 26 focused native checks across lookup, layout-builder and View
targets passed. These search operations do not subscribe. The
remaining originals in this file also assert a state lifecycle callback
count during reparenting; they are not included here.

## Dependency effects on retained moves

The final eight exact originals passed. All 42 registrations in
`widgets/lookup_boundary_test.dart` now have pinned and native evidence.

- :127 and :197: a globally keyed effect subscribes even when its bounded
  inherited lookup has no visible value. A real retained move invokes it
  again without recreating the element. The visible value later appears
  as 4 (behind a boundary) or 6 (formerly absent). A value change hidden
  above the fence does not trigger it.
- :358 and :420: the same moves do not rerun an effect that only reads
  the retained provider without subscribing. This holds both when a
  boundary hid a provider and when no provider existed at all.
- :548, :679, :812, :949: visible widget, nearest state, root state and
  render-object results use their actual retained identities. Missing
  types also leave no dependency. Reparenting a globally keyed
  observer does not run its lifecycle effect again.

The native equivalent is `DependencyEffect`, an opt-in mounted
lifecycle callback with its own subscription scope. Ordinary child
rebuilds do not clear those subscriptions or run the effect. A retained
move rebinds its dependencies to the new ancestry, and unmount tears
them down. All 30 focused native lookup, global-key and inherited-context
checks passed.

### Recheck: pending effect under a cached builder

A later targeted run caught a retained move setting the effect pending but
not invalidating the layout-builder cache. The builder had no inherited
subscription of its own, so the cache returned before the separately
subscribed effect could run. Reactivation now also checks the pending
effect before keeping the cached build. Plain lookup still causes no
callback on a move, and a value change above the boundary remains
silent. All four original move registrations (:127, :197, :358, :420)
passed again, with 32 native tests across lookup, inherited contexts,
deferred key moves and explicit view identity. No new registration
credit is taken for restoring the earlier comparison.
