# Mounted restorable property lifecycle

Reference: `packages/flutter/test/widgets/restoration_mixin_test.dart` at
`ab2912035e160d9cad6306df307576da6128ebdb`.

| Flutter registration | Native behavior verified |
| --- | --- |
| :11, claims bucket | The explicit scope lease prevents a simultaneous duplicate claim. The mounted property initializes to 10, the output lays out at 10 on the first and subsequent frames, and the runtime snapshot stores `foo=10` beneath `hello world 1234`. An instrumented backend confirms one absent read and one default write. |
| :43, claimed bucket with data | An explicitly supplied, prepopulated scope restores `foo=22` before the first displayed frame. The retained child builds once at 22 and the backend confirms one read without reserializing the value. |

The native lifecycle uses explicit leases, scoped typed `Restorable` values,
and mount-time binding, not a Dart `RestorationMixin` on `State`. The tests
compare mounted and backing-store behavior, not Dart callback names or the
byte format of the persisted Dart map. The two unmodified Flutter originals
and three focused native tests passed.

## Disabling and reenabling a mounted property

- **:497**: After mounting and storing 30, disabling removes the checkpoint
  but leaves the mounted value at 30. The control can advance to 40 without
  any extra persistence calls. A new property mounted against the same
  bucket starts from 10 and stores that default again.
- **:535**: A value of 40 edited while disabled is written exactly once
  when reenabled, immediately visible in the bucket, and subsequently
  loaded by a new mount. Repeating the same enabled setting is a no-op.
- A detached property disabled before attachment cannot seed an empty
  scope. All clones share the same persistence flag.

Both unmodified Flutter originals and seven focused native tests passed.

## Unregistering and disposing

- **:571**: Unregistering a mounted additional property removes its
  checkpoint, and stale edits cannot recreate it. Flutter rejects reading
  the property until it is registered again. Incular deliberately retains
  the detached local signal. Its scoped registry now re-registers the
  same unregistered property and starts it at 11 in the now-empty bucket.
  The unregistered-access difference remains.
- **:595**: Disposing the binding leaves 11 in the bucket, immediately
  stops persistence for old clones, and lets a fresh property with default
  22 read the saved 11 under the same key without rewriting it.
- **:621**: A second disposal returns a typed disposed error, including
  through another clone and after a redundant attempt to unregister.

All three unmodified Flutter originals and ten focused native tests passed.

## Unmount and restart

- **:144**: A mounted owner claims the prepopulated `child1` scope. Actual
  unmount disposes the lease, deleting its value and nested subtree even
  while an application clone of its declaration remains alive. A similarly
  named `child10` sibling survives. A stale edit cannot bring the retired
  data back, and the flushed snapshot confirms only the intended data
  was removed.
- **:356**: A mounted control changes from default 10 to 20. A separate
  application instance reopens the persisted checkpoint and displays 20
  on its first layout. Its new typed value does not share the retired
  signal; editing the old value does not change the relaunched view.

Both unmodified Flutter originals and eleven focused native tests passed.

## Restoring while the widget is still mounted

- **:393**: Captures the real runtime snapshot at 20, edits to 30, and
  applies the captured checkpoint to the already-mounted control. The
  first frame after the explicit runtime rebind lays out at 20 with the
  same element. Applying data does not write it again; a subsequent edit
  writes only to the replacement checkpoint, not the earlier scope.
- **:430**: Adds and seeds a second property at 11 using the mounted
  state setter after the first build, changes it to 33, and takes a
  real snapshot. After changing it to 44, restoration returns it to
  33 without remounting either control or rewriting the checkpoint.

Incular uses an explicit pre-frame rebind for a user-requested restore,
rather than Flutter's `restoreState` mixin callback. The two unmodified
Flutter originals and thirteen focused mounted native tests passed.

## Live attachment is not a restore

- **:167** toggles the retained owner's restoration ID from absent to
  present and back. Before the transition, the view displays default 10
  and the dormant bucket contains 22. Attaching the live value writes 10
  instead of restoring stale 22. Detaching and disposing the lease removes
  the bucket, and later local edits do not recreate it.
- **:231** repeats the operation by actually reparenting a globally keyed
  control into and out of the ambient scope. It keeps the same mounted
  output and its live value throughout.

`Restorable::rebind_live_scope` explicitly preserves an already-initialized
value; `rebind_scope` still loads saved data during a real restoration.
Both unmodified Flutter originals and sixteen focused native tests passed.

## Renaming and moving a retained scope

- **:65** and **:107**: Changing the widget's ID, or explicitly updating it
  with its mounted state setter, moves the active lease and all data. The
  same mounted control stays at 22, the old address loses its values, and
  the original lease continues to exclude a second owner at the new address.
- **:292**: An actually reparented globally keyed control moves from
  `fixed/moving-child` to `moving-child`. Its property value, other value,
  and nested data move together. An unrelated value on `fixed` remains.
- All three transitions schedule exactly one snapshot update and do not
  separately write properties. The next real edit writes only at the new
  address. Wrong-owner and live-descendant conflicts cannot mutate data
  or request a save.

Flutter changes the address of its existing bucket object; Incular
transfers the existing lease, and its immutable value bindings explicitly
follow the new address without loading or rewriting state. The three
unmodified Flutter cases and 29 focused native tests passed.

## Duplicate live property registration

- **:471**: A mounted control is registered under `additional` and moves
  to 33. Retrying with the same property or a clone, under the same or a
  different ID, raises the typed duplicate-property error and performs no
  checkpoint I/O. Unregistering releases the ID; registering the same
  property again seeds 11 without remounting the control.
- **:485**: A different property of another type cannot take a live
  `foo` ID or change its value. The typed occupied-ID error preserves
  both values. Disposing the first property frees `foo` but keeps its
  checkpoint, which the replacement loads. Dropping the registry
  releases the replacement's persistence binding without erasing data.

The two unmodified Flutter cases and 22 focused native tests passed.
