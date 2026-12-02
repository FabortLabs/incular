# Unmanaged and managed restoration scopes

All eleven original registrations in `widgets/restoration_scope_test.dart`
passed with the pinned Flutter SDK.

- :12 and :29: A mounted child observes `foo`, then `foo2` from different
  stores without losing its element identity. A null unmanaged scope masks
  an enabled ancestor without deleting its value.
- :37: Incular's required lookup reports that restoration must be enabled,
  then returns the exact new scope for the retained descendant. Its Rust API
  returns a typed error instead of throwing a FlutterError.
- :113, :191, :228 and :261 match the outcomes seen by mounted children.
  They read the parent's pre-existing child1/foo = 22 on first use. A null
  ID disables and re-enables the same child. A globally keyed scope follows
  a valid ambient parent when inserted and loses the bucket when moved out
  again, retaining both element IDs. With neither input, the child is still
  mounted and sees no bucket.
- :91, :134, :168 and :269 have verified differences. Flutter claims an
  empty bucket immediately. The native rooted wrapper only resolves an
  address until a child writes. Updating its ID switches the address but
  does not rename the old store location. Removing the wrapper unmounts
  its child but intentionally preserves native stored data. Moving the
  globally keyed wrapper also keeps the child mounted, but old handles
  still write the old path, and new handles write the new one. The
  original 11 and fixed sibling 33 survive a new-path write of 44.
- The native RootRestorationScope is not the non-root managed Flutter
  widget. Native runtime APIs separately support explicit empty claims,
  rename, disposal and owner-checked relocation. Native mounted handles
  still cannot follow an ancestor's renamed address automatically.
  These are paired comparisons against the nearest native wrapper, not
  claims that the missing managed Flutter API has been implemented.

Fifteen focused native widget tests passed in this batch. All eight
non-root originals were rerun without modifying the upstream tests.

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
