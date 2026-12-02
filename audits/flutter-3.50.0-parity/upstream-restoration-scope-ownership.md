# Restoration scope ownership

Five pinned `services/restoration_bucket_test.dart` cases passed.
The native restoration tests use the real manager and persistence
store, not name or declaration matching.

## Same-turn handoffs

The original :237 and :275 now pair. Incular's ordinary `claim_scope`
still rejects duplicate live paths. For a deliberate replacement,
`prepare_scope_handoff` creates a fresh private scope. It cannot read the
incumbent's values, and its writes neither mutate the incumbent nor
trigger a save. Once the previous lease is released, a single
replacement can atomically commit; the resulting lease keeps ownership.
The new value survives application restart, the old value does not,
and the similarly named sibling stays untouched. A second pending
replacement prevents both from committing and publishes no snapshot.
Dropping the duplicate permits the surviving replacement to commit.

The native controls also ensure use of the normal claim during a
pending handoff is rejected, live descendants prevent deletion, and
reset invalidates an uncommitted replacement. These are supplementary
native safety controls, not new upstream registrations.

:200 is a paired difference. Finalizing while the previous owner is
active fails without a save or a change to the incumbent's data. The
native diagnostic now returns both optional owner labels and the full
scope path, even when the replacement used a separately constructed
handle to the same path. Flutter formats these in a thrown assertion;
Incular keeps the typed error and exposes the names separately. The
named claim retains its name through a committed handoff and relocation,
and release removes it. The data survive shutdown without serializing
any owner label. The unchanged original and 14 native checks passed.

:13 is partial: native writes,
overwrite, deletion, absence and persisted null are tested, but the
raw map format and Flutter diagnostic owner do not match Incular's.
All 36 focused native cases passed.

## Explicit disposal and empty storage

:291 now pairs. Explicitly disposing a live scope claim removes its
snapshot data and schedules a save. A subsequent claim with the same
stable key starts fresh. This is different from dropping a native
lease, which releases ownership without deleting stored values.

The persistence parts of :305 and :325 also match: disposal erases
nested values and empty child metadata, preserves an unrelated sibling
until it is separately disposed, and omits empty scope metadata on
disk. They remain partial because Incular keeps an empty `state` map
in its versioned wire format and applications release descendant
leases explicitly rather than through Dart bucket-object lifetime.
Three original Flutter and 14 focused native tests passed.

## Child scope values and removal

Pinned `restoration_bucket_test.dart:65` and its root control :13
passed. An Incular child scope now returns the previous JSON value
when taking a key. The runtime test reads an existing child value,
overwrites it, adds a boolean, takes the old value, and checks each
actual save. Taking a missing key leaves the save counter unchanged.
An explicit null survives restart and is still returned separately
from absence. The equivalent staged handoff operation does not dirty
the persisted store before the new scope is committed.

This is still partial for :65: the application store uses a namespaced
JSON document rather than Flutter's engine bucket map, and the child
does not have Flutter's arbitrary debug-owner object. Sixteen focused
runtime checks and the default core backend control passed. The
existing unregistered-restorable regression is tracked separately.

## Same-named child bucket and parent value

The pinned authored probe writes an ordinary value and creates a child
bucket using the same ID. Disposing the child leaves the parent's value
and a similarly named sibling intact. Incular's flattened snapshot
previously removed both the child value and the exact same-named key in
the parent. Now only descendant value paths are deleted. Exact child
bucket metadata still goes away, and a replacement claim cannot erase
the parent's value. The mounted fixtures verify explicit removal,
claim disposal, handoff and restart. The pinned probe, both nearby
originals and all eighteen focused native cases passed.

## Moving saved scope state

All four pinned Flutter originals passed. The same-ID rename (:357)
and same-parent adopt (:466) match: moving to the same address, including
an independently reconstructed address, leaves an active claim and its
stored data intact without scheduling a save.

The changed-ID rename (:372) and cross-parent adoption (:505) remain
partial. Incular can relocate inactive saved state to an unused address
in the same application or window root, in one save. The native tests
check nested metadata and empty children, escaped keys, null, the old
address, same-named parent values, and reopening the state from disk.
Unlike Flutter, Incular does not retarget existing scope handles or
move active claims. Rejected moves do not save or change stored data.
Ten focused native bucket tests passed and the public facade compiled.

## Bucket allocation and disposal events

Pinned `services/restoration_bucket_test.dart:636` passed. The native
counterpart exercises three real scope constructors over a storage
backend: an empty detached path, a root, and an existing child bucket.
Each observed bucket publishes one create and one disposal event
with the same identity, and the three identities are distinct. The
child still reads and updates its existing value; cloning the handle
does not publish another bucket or dispose it before the last handle
is dropped. In debug, tracking is armed only when allocation
observers are already present. There is no release storage or event
overhead. The seven focused memory-event tests all passed.
