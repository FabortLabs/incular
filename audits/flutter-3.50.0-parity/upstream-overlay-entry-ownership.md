# Manual overlay entry ownership

Pinned `widgets/overlay_test.dart:1412` passed. A manual entry now has
one live owner, shared across its clones. Inserting it again in that
owner or in a different owner returns the corresponding Flutter-style
diagnostic before touching either collection. Relative insertion
checks the same rule. Explicit removal releases the entry, and the
last handle to a store can disappear without retaining its entries.

The native tests mount a real Builder subscribed to both collections.
Rejections produce no additional build and leave the entry order
intact; removal and re-insertion preserve identity and notify normally.
Two focused native tests and the public facade check passed.

This registration is now paired. A handle acquired from a mounted build
context is tied to that mount. After replacing the entire host, the old
handle rejects insertion as disposed *before* inspecting any entry owner.
The live replacement host reports the different owner if the old entry was
not yet removed. `try_insert_with_diagnostics` supplies the corresponding
ordered Flutter-style entry, destination and existing-owner properties.
The original standalone Rust collection remains usable offstage, with no
rendered element affected.

The mounted `an_unmounted_overlay_handle_rejects_inserts_before_checking_the_entry_owner`
control verifies the three failures, a successful insertion, a real host
replacement, and cleanup. Clip regression evidence still locates the
actual mounted clipping ancestor and checks its stable render identity and
pixel clip mode after each update; it no longer hard-codes a transparent
scope-wrapper depth.

## Atomic batch insertion

All three pinned originals (:379, :438, :497) passed. The native overlay
now inserts an ordered group at the top or immediately above or below
a live entry. Preflight checks the anchor, all owners and repeated
identities before attaching a single entry. Rejection leaves the visible
order, render identities and ownership intact.

The mounted native host verifies the display-list paint order and actual
pointer target in all three placements. It keeps the original base
element. Three authored pinned Flutter probes verify the same retained
base and topmost pointer target. The native store tests check atomic
failure for an attached entry, a repeated identity, and a missing
anchor. An empty group is a no-op. One mounted native test with all
three placements and three native ownership tests passed.

The originals are now paired through the explicit `OverlayEntry::from_builder`
path. In the real mounted host the exact build order is Base–New1–New2
at the top, New1–New2–Base below, and Base–New1–New2–Top above Base.
Rejected batches produce no builder callback. The immutable
`OverlayEntry::new` descriptor path still preserves its optimized behavior.

## Rearranging mounted entries

Pinned :568, :641 and :715 passed. The native host uses the exact
initial and requested orders, including the newly attached fifth
entry. Unmentioned entries stay together in their original order and
can go above or below a requested anchor, or at the top. The physical
paint order, all four existing element identities, and pointer result
survive each reordering. Reapplying the same ordering is a no-op.

The three authored pinned cases confirm the top hit and original
element identities. The native store releases extra declarations only
after installing the new list and releasing its borrow; a destructor
that reads the overlay sees the already-committed order. Two focused
mounted tests and four native ownership cases passed. The explicit
builder host now also produces the exact Flutter sequences for
`rearrange`, `rearrange above` and `rearrange below`: [3, 4, 2, 0, 1],
[3, 4, 2, 1, 0] and [3, 4, 1, 2, 0]. Reapplying an unchanged order
does not rebuild entries. All six unchanged originals and the current
17-test native target passed; all six entries are paired.

## Mounted lookup and default clip

Pinned :916 and :1381 now pair. The public host displays the actual
entry children and exposes its state to their build contexts. Looking
up the nearest overlay from a hosted entry finds its owner; the same
Builder outside that host finds none. A positioned visible 20×20 child
inside the 800×600 host paints between the default full-viewport
rectangle clip and the restoration of the clip stack, even without
layout overflow. Each mounted entry owns a local wrapper key so an
entry child's own key is not overwritten. All three focused native
host/order checks and both pinned originals passed. The host does not implement Flutter's disposed-host diagnostics.

## Retained clip updates

Pinned :1330 pairs. The host starts with HardEdge and can set each of
the four modes without replacing its clip render or entry element.
The actual retained clip is absent for None and the local 800×600
bounds for all active modes. The submitted paint commands use the
specified hard, antialiased, or isolated coverage, and None emits
no clip. The pinned original and all four focused native overlay
tests passed.

## Opaque entries and non-retained content

Pinned :965 pairs. An entry starts non-opaque and can be marked opaque
while detached without affecting any host. Once inserted, it removes
lower, non-retained entries from the mounted tree. The native test
checks actual paint and pointer input as well as element absence. A
tap outside a small opaque entry does not fall through to the removed
base. Clearing opacity through a retained entry handle reveals the
base and remounts it with a new element identity. All five mounted
and four native ownership checks passed.

## Covered entries that maintain state

Pinned :1014, :1087, :1159 and :1256 pair. A bottom entry with
`maintain_state` stays mounted when above it an entry becomes opaque
or a new opaque entry is inserted. Retained child elements and their
one-time builder counts are unchanged. Paint, taps, semantics, focus
and ticks are suppressed for covered content. The tests dispatch
real pointer input, verify labels with and without a warm layout,
and reveal the original bottom element again.

Covered entries skip layout rather than acting like ordinary Offstage.
A never-laid-out LayoutBuilder has no constraints to rebuild with.
Previously laid-out dirty builders can update using their last
constraints without laying out the children. Two ordinary Visibility
matrix controls and the targeted native overlay and LayoutBuilder
checks passed. Neither hidden path replaces the existing child state.

## Lookup boundaries

Pinned :1600 pairs. An entry built beneath LookupBoundary cannot find
its enclosing outer Overlay. The native control also mounts an inner
host on the same side of the boundary and verifies its child receives
that inner state, not the original outer one. Both focused cases passed.
This is the optional lookup contract, not Flutter's verbose required
lookup failure diagnostics.

## Entry mount lifecycle

Pinned :1490, :1522, :1543, :1550 and :1575 pair. Insertion/removal
change the store immediately, but listeners follow the actual retained
mount. Two insert/remove cycles produce true/false/true/false after
the corresponding frames, and never before. A final false still
arrives if a detached entry is disposed before its element unmounts.
Disposal while attached, double removal by the entry handle, and
adding a listener after disposal return typed errors. New listeners
are rejected on disposed entry handles even before the final frame.

Observation is mount-scoped and not an inferred list length. A clone
shares the same entry lifecycle. The native host's regular retained,
opaque, clip and rearrangement tests still pass. All five pinned
originals, twelve mounted tests and four ownership controls passed.

## Sizing a manual host from its content

Pinned :1777 pairs. An unconstrained host measures its topmost
visible eligible entry, not the biggest overlapping child. A
123×456 base establishes the geometry; a 600×600 non-sizing entry
does not change it. Inserting a 222×111 eligible entry changes it
to 222×111, removing the unrelated entry keeps that size, and
removing the new sizing entry restores 123×456. Existing visible
entries keep their elements while the host changes size. Actual
positioned wrappers keep their keys between natural and fill modes.

The pinned original and thirteen focused native overlay tests passed.
This section covers successful sizing with an eligible child, not the
separate diagnostic paths for an invalid configuration.

## Invalid sizing reports and recovery

Pinned :1843, :1862, :1895 and :1949 pair. An unbounded host with
no entry, only a positioned entry, or only an ineligible child
reports the original missing sizing-child summary. A bounded host
that explicitly sizes to its content reports the corresponding
content-sizing error without an eligible entry. The retained host
reports a typed layout error before arranging invalid children.
Inserting a suitable entry recovers the same host on the next frame.
All four pinned originals and fourteen focused native overlay cases
passed.

## A mounted overlay wrapping a child

Pinned :1738, :1762 and :1927 pair. Replacing the wrapped base
from "Hello World" to "Bye, bye" keeps its actual overlay state:
inserting through the originally captured state paints a new
entry on top after the update. The default unbounded version with a
Center and the explicit content-sized version with finite loose
constraints both produce 123×456 from the child. The host keeps its
per-mount state and its managed base identity across builds.
Three pinned originals, sixteen targeted native overlay tests, and
the no-default public facade check passed.

## Covered entries that size the host

A pinned authored pair verifies the exception to skipped layout:
a 123×456 maintained sizing entry stays eligible underneath a
non-sizing opaque one. It keeps its original element and still
supplies dimensions but contributes no semantic label or input hits.
Without retention the covered entry is ineligible. Incular also
verifies that disabling retention on the mounted entry with no
remaining sizing source returns the typed layout error.

The two pinned authored cases and seventeen native overlay checks
passed. This is not an extra original Flutter registration.
