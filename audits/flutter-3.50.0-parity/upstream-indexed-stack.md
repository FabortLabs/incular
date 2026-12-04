# IndexedStack: selection, focus, positioning and layout policies

All 16 originals in widgets/indexed_stack_test.dart passed on the pinned Flutter 3.50.0 checkout. The focused Rust runtime target runs 12 tests: six pass and six intentionally fail.

| Registration | Result |
| --- | --- |
| :12, :18, :368 | Empty stack mounts without exceptions with or without a Center. |
| :27 | Partial mismatch. All three child elements remain mounted, but each Incular test frame invokes every custom painter, vs just the selected painter in Flutter. The Rust test queries mounted keys, not Flutter's skipOffstage finder. |
| :73 | On overlapping children, a tap goes solely to the selected index before and after changing selection from 0 to 2. |
| :104 | Reference only. No equivalent public inherited Visibility.of query was identified. |
| :138, :167, :378 | Reference only. No public null index. A positive invalid index is not a safe substitute because pinned Flutter rejects it. Rust has no public Flutter-compatible skipOffstage finder contract. |
| :196 | Mismatch through real Focus widgets with external nodes. A hidden node reports focus after the direct request while the active node also still reports focus. A second test using KeyboardListener verifies that delivered keys still go only to the selected branch: [0,0,1,1]. Do not confuse erroneous focus flags with misrouted keystrokes. |
| :242 | The hidden overlapping gesture child receives no tap; the same location activates it when selected. |
| :264 | Partial mismatch. Positioned child (10,20,30,40) instead lays out at (0,0,0,0); ordinary Stack with the same child is a passing control. Flutter-specific StackParentData and inherited sibling Visibility assertions are not mapped. |
| :307 | The same retained stack render object changes from default HardEdge to AntiAlias. This checks property propagation, not raster quality. |
| :325 | Loose, Expand and Passthrough transmit exactly the expected constraint tuples to the actual layout builder, including min sizes. |
| :389 | Reference only. Negative selection has no representation in the Rust usize API. |
| :400 | Rust completes layout with index 2 and two children, where Flutter asserts. |

The existing Incular `stack_layout.rs` tests explicitly expect an out-of-range index to hide all children and to allow a later valid selection. Treat the stricter Flutter assertion as a contract decision, not a tested break in an existing Incular caller. That earlier suite also proves index changes update the hit target, but does not compare outgoing pixels. The independent `flutter_indexed_stack_parity.rs` test already covers W04's default ambient-RTL geometry.

Additional observable check: fresh Rust mounts for indices 0, 1 and 2 each return the correct selected-color rectangle. In a retained 0 → 1 → 2 transition with the same children, Runtime::run_frame returns the rectangle for index 0 on all three frames, even though input tests show hit testing follows the selection. This assertion observes the runtime display list, not a native GPU pixel readback.

Run: cargo test --locked -p incular-runtime --test flutter350_indexed_stack_parity -- --nocapture.

## Windows wgpu readback

The separate Flutter 3.50.0 raster fixture repumps the same IndexedStack with selections 0, 1, 2, 0 and passes. The focused Windows target uses WgpuRenderer to present to a hidden native window and captures RGBA at device ratio 1. The expected green/blue interior still reads red after changing to index 1/2. Three interior samples differ on each of those frames; all four immediately adjacent outside samples stay black. Each fresh Rust mount correctly presents its requested color. This confirms the display-list failure reaches raster output in the tested runtime-to-wgpu path.

References: run-reference-probe.ps1 -Test indexed_stack_raster_test.dart. Set INCULAR_DESKTOP_LIVE_TESTS=1 and run cargo test --locked -p incular-desktop --test flutter350_indexed_stack_raster -- --nocapture.

## Retained selection and painting repair

On a selection-only update the retained compositor swaps the attached child
layer, even when the element order is unchanged. Only the current selection
records pictures; a hidden painter keeps its pending work and records the
latest descriptor only when selected. An unchanged selected picture can
be reused after hiding and showing it again. The runtime regression cases
for retained color and selected-only paint now pass, as does the additional
hidden-update control. The Windows wgpu test passes all seven pixel samples
on each retained selection (0, 1, 2, 0) and the three cold mounts.

The focused runtime suite at this point passes nine tests; four separate
checks for focus state, Positioned geometry, and positive invalid index
still fail. The repair does not change those behaviors.

## Explicit no selection

The pinned originals at lines 138, 167 and 378 were rerun successfully.
Lines 138 and 378 now pair: a stack with no selection keeps the 200×200 child
layout without accepting its tap, and two shrink children mount without an
error. A separate retained check proves the selected child's element stays
mounted while its paint, focus and hit target are excluded. The line 167 Flutter finder
contract is compared below using the retained offstage diagnostic.

The pinned Flutter raster fixture and the native Windows wgpu target now
agree at all seven sampled pixels over six retained frames: 0 → none → 1 →
2 → none → 0. They check inside, adjacent outside and edge pixels; both
unselected frames are entirely background at the sampled positions. The
three original cold-mount color controls still pass.

Across the focused IndexedStack runtime and Stack widget targets, 39 Rust
checks passed. The sole red check is still the deliberate divergence for a
positive out-of-range index. No-selection is explicit and does not depend
on the out-of-range behavior.

## Actual baselines

Two authored, pinned Flutter controls pass. A retained IndexedStack passes
its selected text baseline (including center alignment's vertical offset)
to an outer Baseline widget. Selecting no child or a baseline-free child
returns no actual baseline without changing the stack's 200 px height.
A plain Stack instead takes the highest actual baseline among all children,
including Positioned children whose offsets and relative order disagree.

Both new Incular runtime controls failed before the fix (both reported no
baseline), then passed after the fix, along with all 23 existing stack layout
checks. The independent LayoutBuilder forwarding test is still red and is
tracked in the [LayoutBuilder audit](upstream-table-retention-and-layoutbuilder-baseline.md).
These authored controls do not add original registrations to the coverage count.

## Current focus, positioning and selection validation

The exact Flutter originals at :27, :196, :264 and :400 passed again. Before
this change, the current Incular runtime target already passed selected-only
painting, selected-only programmatic focus (including requests on externally
held hidden FocusNodes), and Positioned geometry. It still silently accepted
a positive index equal to the child count.

In debug builds, Incular now rejects a positive out-of-range index with a
typed configuration error. The supported way to deliberately hide every
child is `index(None)`. The default index zero on an empty stack remains
valid. A native retained-update control confirms a rejected update leaves the
previous children and hit target unchanged.

The focus and positive invalid index originals are full behavior matches.
At this checkpoint construction and Positioned were partial comparisons.
The later retained onstage and inherited selection checks below close
those separate observations.

Both native targets passed after validation was added (40 focused tests).

## Inherited selection and reparenting

Pinned originals :104 and :264 and their native ports now pass. All
three child branches publish their selection-aligned Visibility.of
value for none, first, middle, last and none. Changing only selection
rebuilds only the outgoing and incoming visibility readers; identities
stay mounted. A Positioned child is still directly attached to the
IndexedStack, has the original 10/20/30/40 box, and its ordinary sibling
reads false. The inherited scopes do not add render wrappers. A native
keyed reorder also verifies the result is the conjunction of selection
and outer box Visibility, with no branch remount.

The authored global-key control exposed a pinned Flutter edge case:
the same Builder reads false while hidden, reads true after moving
outside the stack, moves back selected, and still displays true in
the offstage tree when deselected. A forced rebuild on the very same
element reads false. Incular rebinds on the move and reads false upon
deselection without forcing a fresh descriptor. This divergence is a
stale retained dependency in the authored reference, not a change to
the original :104 or :264 expectations.

### Rebinding a default visibility read

A later focused run exposed stale visibility after moving a GlobalKey
from ordinary content to a selected branch, then hiding it. Its
unscoped default read had no provider to subscribe to, so the move
discarded the old context without rerunning the reader. The default read
now counts as a retained inherited dependency, keyed to the outer
environment until the context changes. The mounted control again reads
false, true, true, false without rebuilding the descriptor or replacing
the GlobalKey element. A core control also verifies that adding a
relevant provider invalidates a default reader, but unrelated providers
and writes after detach do not. This preserves the deliberate correction
over the stale pinned authored edge case above; it adds no registration.

### Signed selection input

The pinned originals for no selection, negative selection, and a positive
selection beyond the child range passed. Native typed indices are unsigned;
the checked signed entry point now rejects -1 explicitly rather than
making callers cast it or conflate it with no selection. In a retained
scene the rejected input leaves the original element and tap target
unchanged. A valid signed 1 selects its own target; None keeps both child
layouts but dispatches to neither. The original default and upper-bound
paths continue to use the native typed index.


## Mounted children and selected-only offstage inspection

Exact pinned Flutter registrations :27 and :167 passed again. In the
first native counterpart all three keyed text descendants remain
mounted and measured at each selected index. The retained stack marks
only the selected branch onstage, and only its real painter callback
runs; the ordered trace is [0], [1], [2].

The other native test keeps the same five text descriptors mounted
from no selection through all five choices and back to none. It
queries all five original identities and filters the stack's typed
offstage diagnostics. Default onstage results are zero, then exactly
the selected branch, then zero; including offstage always returns
all five original identities. The actual render participation agrees
with those diagnostics. This compares the behavior Flutter's finder
observes, not Dart's tester framework API. The two focused native
targets passed all 22 tests.

## Keyboard clients on retained editor tabs

The authored pinned editor probe switches from a focused first tab to
the second tab, then to no selection, then back to the first. Both
mounted editors retain their identities and text. Each hidden editor
clears its host connection once. Requesting Focus on an inactive tab
does not open a client, and making it visible does not reopen one
without a fresh request. The second editor accepts its own edit.

Native compares those same focus and host commands, then sends a
late edit for the first client while the second is active and verifies
both texts are unchanged. With a collapsed selection and explicit
caret colors, only the focused tab's caret appears in the display
list when each editor is reselected and focused.

The native invariant checker formerly reported an inactive editor's
parked paint as a broken ancestor flag. It now checks the same child
subset as the painter: excluded retained children may wait without
dirtying the onstage parent, while visible children must still
propagate their pending paint. No paint path was disabled or added.
All 45 focused visibility, stack, keyboard and ListView repaint
controls passed. This authored probe adds no registration credit.
