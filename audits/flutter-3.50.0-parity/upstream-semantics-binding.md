# Flutter 3.50.0 semantics binding and owner

Both pinned originals passed, and the retained Runtime tests match:

- `semantics_binding_test.dart:135`: for an 800×600 physical view at
  DPR 2, a 100×50 target translated by (40,20) reports that exact
  rectangle in logical view coordinates. Incular receives a real view
  metrics event and uses the retained semantic node's bounds.
- `semantics_owner_test.dart:12`: removing the labeled subtree removes
  its semantic node. A subsequent ShowOnScreen referencing that old
  node does not panic or handle a different target.

These cover a valid single-view lookup and stale framework action
dispatch. They do not exercise OS accessibility adapters, cross-view
lookups, or invalid view IDs.

Rust target: `flutter350_upstream_semantics_binding`.

## Ordinal sort keys and role updates

- `semantics_test.dart:553`: all 16 differently named comparisons
  match, with unnamed keys first and names overriding numeric order.
- `:528`: all eight numeric comparisons for equal names match. The
  separate assertion for comparing to a different sort-key subclass is
  not a Rust runtime operation for this concrete, typed API.
- `:453`: changing a generic node to Tab marks the same node dirty
  without a geometry update. Rust tracks this with revision deltas and
  has no separate Flutter "none" role, so this is partial.

An authored probe also verifies UTF-16 group-name ordering and that
positive and negative zero are ties. The mounted Rust test previously
reordered the signed-zero siblings; using the ordinal comparison now
retains their traversal order. All 33 focused Rust semantics tests
passed. Groups still keep their relative traversal positions; the
public key comparison does not globally reorder named groups.

## Touching traversal grid

Pinned `traversal_order_test.dart:11` passed. The new replay uses
an actual `WidgetsApp` without an explicit grid semantics container.
The preserved navigation and route scopes publish all nine separate
50×50 touching cells. The final AccessKit update contains the host
root (ID 0), navigation and route scopes (IDs 1 and 2), and the nine
row-major leaf IDs 3 through 11, as in the original initial tree.
AccessKit exposes a static text label in its native Label role/value
rather than in Flutter's field name. The retained graph also checks
the actual horizontal and vertical contacts between adjacent cells.

The previously unlabeled navigation scope omitted its reading
direction. It now inherits LTR from the app in this fixture, and the
inner route remains directionless, matching the original. All 17
focused mounted navigation and native semantic checks passed. This
does not assert broader numeric ID reuse policy or spoken output.

## Positioned sibling traversal

The authored pinned probe places "below", "right", and "left" in
declaration order. Flutter traverses both upper siblings before the
lower one, using LTR or RTL within the row, even when the upper boxes
overlap. The Rust baseline instead returned declaration order.

Semantic sibling lists now use parent-relative layout geometry before
applying ordinal sort-key runs. Bounds changes mark the affected
ancestor lists. The retained test moves one node in the compositor,
preserves its ID and layout count, and observes the updated reading
order. The corresponding Flutter transform keeps the same ID as well.
All 27 targeted Rust semantics tests and three authored Flutter cases
passed. These checks do not certify every rotated, degenerate, or
portal-grafted arrangement, nor the native screen-reader traversal.

## Accessibility focus blocking

Pinned Flutter distinguishes a blocked node from a blocked subtree.
An explicit None on a child does not override its parent's subtree
block. The retained Rust scope publishes the effective blockade
without removing either node or child's other actions. The direct
semantic Focus action is refused for blocked nodes, but actual
keyboard focus and keyboard dispatch stay independent.

- `widgets/semantics_test.dart:1167` matches the retained parent's
  unblocked-to-subtree update; both parent and child receive the flag.
- `:875` and `:940` match node/subtree propagation with both explicit
  and default child settings. They are partial because Rust does not
  expose the originals' custom semantic action descriptors.
- `:1149` matches clearing explicit focused metadata on a blocked
  node. Rust uses its effective block type and false boolean in
  place of Flutter's separate flag and nullable focused value;
  its independent action control uses Activate, not a custom action.

The authored Flutter control keeps an actual FocusNode focused and
delivers keys across all three modes. The mounted Rust control likewise
retains the node IDs, focus and activation callbacks. Merging retains
the strongest block. All 33 focused Rust tests and four named Flutter
originals passed. No native assistive-technology run is claimed.

## Label absorption in blocked subtrees

Five exact originals at `widgets/semantics_test.dart:875,940,995,1043,1098`
pass on both sides. The first two now use two real custom action
descriptors. A subtree block marks the parent and both children;
a node block marks only the parent. Both modes retain and can dispatch
the same actions, including when the child explicitly supplies None.

An explicit MergeSemantics still joins both labels and the node-block
flag. Without explicit merge, a node block keeps the unblocked parent
and children separate. A subtree block now absorbs compatible inherited
label fragments, so the subtree has one blocked label and does not
merge upward into the unblocked parent. Before this change, its two
plain labels remained as separate children.

The authored `blocked_semantic_label_merge_test.dart` checks changing
a merged label, promoting it to an explicit child, and absorbing it
again. The owner and an unrelated explicit boundary keep their IDs
throughout, and the unrelated child remains blocked. The implementation
limits this implicit merge to compatible labels and preserves richer
annotations, actions, explicit nodes and their child geometry. This
is not a general port of Flutter's semantic conflict reducer or a
native assistive-technology check. All 37 focused Rust tests passed.


## Blocked input focus has no semantic value

Pinned `widgets/semantics_test.dart:1149` pairs with the mounted
explicit container, blocked subtree, focused declaration, and real
custom action named `action1`. The published focus tri-state is absent,
not false. The action remains registered and executable. In the retained
transition controls, removing the block publishes true or false according
to the declaration, and reapplying the block restores the absent state.
This is distinct from clearing an actual keyboard FocusNode.

## Independent platform and application demand

Pinned `semantics/semantics_binding_test.dart:11,50,78` passed. A native
window now combines its platform accessibility request with scoped
application handles. The two original listener sequences pair:
the first handle enables semantics, the second and platform toggles
do not duplicate notifications, and the last release disables it.
If the native host already requested semantics, taking and releasing
a handle does not disable it.

The native tests read actual published semantic nodes. The first
handle schedules a frame which adds the labeled node. Dropping the
last handle wakes the UI owner and releases the projected node on
the next frame. A handle surviving window closure cannot affect a
new window in the same slot. The explicit owner lifetime comparison
is verified below.

All 21 focused native accessibility activation, owner and restart checks passed.

## Unknown geometry targets and handle allocation events

Pinned `semantics_binding_test.dart:93,103` passed. The native geometry
query reads a mounted label's real 100-by-50 view rectangle, rejects an
unknown alternative view before lookup, and reports a distinct unknown
node error for a valid view. A separate control rejects the live window's
slot with a stale generation. Rust reports typed errors rather than
Dart assertions; the retained single-view geometry test still covers DPR.

A real scoped semantics handle emits one creation and one disposal
with the same non-address identity in the debug allocation registry.
The test separately observes the window's effective semantics state
enter and leave. Release builds have no event storage. These changes
were independent of the owner lifetime work below.
Seventeen focused native semantics tests passed.

## Native tree activation handshake

Both separate Flutter semantics binding registrations passed. A native
tree binding now receives the current effective setting immediately,
even if platform demand was enabled before it subscribed. It also
receives exactly false → true → false across the first and final
application handles, without treating intermediate handles as separate
native state changes. The retained fixture drains the queued closure
and confirms the disabled tree has no published root. The existing
change-only observer still does not replay. Twenty targeted runtime
tests passed.

### Checked sort-key comparisons

Pinned `semantics/semantics_test.dart:521` and `:528` passed. The
borrowed Rust sort-key API rejects different concrete kinds before
considering either the group name or payload. A typed incompatibility
error represents Flutter's assertion without executing either ordering.
The eight equal-name ordinal comparisons preserve less, equal, and
greater results for both unnamed and named keys. The controls also
compare two differently named custom keys of the same type without
allowing their numeric values to reorder the groups.

Mounted traversal uses the same compatibility check when partitioning
siblings into contiguous runs. It still leaves other types and group
runs in their original positions. The fourteen direct semantics and
five mounted traversal tests passed.

## Synchronous owner lifetime and stale actions

Pinned `semantics_binding_test.dart:78` passed. The active
`Runtime::semantics_owner` is absent without demand and available
immediately after acquiring the first handle, before pumping a
frame. It is absent again immediately after dropping the last
handle. Layout and native projection still populate nodes on a frame.

The previous Runtime accepted a late native activation before its
scheduled disposal frame. It now rejects that action immediately.
A drop followed by reacquisition in the same UI turn also retires
the old generation. The test verifies a fresh native ID after
collection and observes that only the new node can fire its callback.
The arena backing memory can be reused; the old semantic nodes
and action identities are not.

Thirty-seven focused native tests passed. A separate
accessibility-focus-block test fails at its Focus action inventory
assertion on the previous published revision too, and was excluded
from this verification rather than counted as passing.

## The labelled node does not own its child's Focus action

A follow-up pinned Flutter probe uses a real FocusNode with semantics
included beneath the explicitly labelled semantic container. The label
describes focus but does not advertise an input Focus action. The
distinct focus child owns the action; both flags disappear under
a subtree block without removing real keyboard focus. Flutter still
includes the child action in its framework data when blocked; Incular
keeps that action out of the blocked native inventory and rejects
dispatch. Neither system moves the actual keyboard focus for that
block.

The old native fixture asserted ownership on the label itself. The
corrected test now checks both boundaries, dispatches Focus to the
actual child, verifies Activate on the label, and sends physical
keys through all three block modes. All 25 focused activation and
binding tests passed without exclusions. This authored comparison
does not add original-registration credit.
