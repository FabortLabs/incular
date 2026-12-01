# Unmanaged and managed restoration scopes

All eleven original registrations in `widgets/restoration_scope_test.dart`
passed with the pinned Flutter SDK.

- :12 and :29: A mounted child observes `foo`, then `foo2` from different
  stores without losing its element identity. A null unmanaged scope masks
  an enabled ancestor without deleting its value.
- :37: Incular's required lookup reports that restoration must be enabled,
  then returns the exact new scope for the retained descendant. Its Rust API
  returns a typed error instead of throwing a FlutterError.
- :91, :113 and :191: The mounted RootRestorationScope resolves a stable
  descendant address, prefers the ambient scope to the explicitly supplied
  root, reads the parent's pre-existing `child1/foo = 22`, and disables and
  re-enables restoration without remounting the descendant. Partial: the
  root wrapper does not manage a mounted child claim or serialize empty
  claim metadata like Flutter's non-root RestorationScope.
- :134, :168 and :269: Native runtime tests verify persisted subtree rename,
  reparenting and explicit disposal across restart. The runtime also supports atomically
  moving one explicitly owned live claim, but its scope addresses are
  immutable and callers must rebind mounted consumers to the new address.
  Flutter tracks one managed bucket identity through widget update and
  reparenting and removes its data on widget disposal. These cases remain
  partial.
- :228 and :261: The native unmanaged wrapper can mask or restore the
  inherited scope for a retained descendant; a null ID also disables the
  rooted variant. Neither proves Flutter's non-root managed behavior while
  moving a globally keyed scope between ancestors, or tests a mounted
  non-root managed widget with both inputs absent. These remain partial.

Native tests: `flutter350_restoration_scope_widgets`,
`flutter350_scrollable_restoration`, and
`flutter350_restoration_bucket_parity` (focused targets only).

## A live child of a moving scope

The authored pinned Flutter probe `restoration_live_child_reparent_test.dart`
moves an outer, globally keyed scope out from under `fixed` while an
independent `live` scope remains mounted underneath. Both original bucket
objects and child states survive. Writing 44 through the live child's
existing bucket writes at `moving-child/live`, not the former path.
Removing the child clears only the new `live` subtree, not the moving
parent's value 11 or the fixed sibling's value 33.

The native control
`a_claimed_relocation_rejects_the_wrong_owner_and_live_descendants_atomically`
passes in `flutter350_restoration_mixin`. It intentionally rejects the
same overlapping live claims with `ActiveScope`, keeping the source value,
destination and save count unchanged. Native claims and value handles
cannot yet follow a live ancestor's new address; the guard prevents stale
writes or deletion. This authored probe adds no upstream registration
credit.
