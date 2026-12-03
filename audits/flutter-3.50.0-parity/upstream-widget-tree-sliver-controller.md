# TreeSliver controller and bulk transitions

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`.

Seven selected `widgets/sliver_tree_test.dart` originals and their seven native equivalents passed. They exercise lookup of the same owned node, expanded state and active state separately, immediate expansion versus deferred removal after collapse, individual expansion followed by bulk collapse, individual collapse followed by bulk expansion, and the 10/0/50-pixel indentation values. The native controller fixtures mount the actual stock TreeSliver.

The two additional authored comparisons found a defect that the original final-state checks missed. Bulk expansion of active branches A and B used to snap geometry and notify nobody. It now silently expands hidden branch C under A before invoking the callbacks for B then A. Callbacks read the new branch state; C gets no direct event until it is active. With animation enabled, a real retained frame has separate animated clips and the collapsed descendants persist until settlement. Animated bulk collapse calls B, A and then C, whose row is still active as its parent begins collapsing. Repeating a settled bulk expansion now changes neither callback log nor revision.

All 17 focused native tree tests passed. The two authored Flutter callback/clip controls passed with and without motion and add no original registration credit.

## Controller lookup and custom toggle targets

The pinned supplied/default controller lookup and `.toggleNodeWith, onNodeToggle` registrations passed. Native mounted row builders now find the nearest typed TreeSliver controller, including the stable owner provided by the caller. Stock and custom rows use the same inherited controller to toggle a node. Native pointer events first collapse the original expanded branch via the stock disclosure arrow, then update that same retained tree to use a whole-row target. The branch stays collapsed through the change. Tapping the text expands it and fires exactly one callback for the same node. All 22 focused native runtime and widget checks passed.

## Animation style, placement, and edge clipping

TreeSliver now passes its actual toggle style to custom builders and applies the configured curve and duration to both the branch animation and stock disclosure rotation. The pinned style registration compared linear/150 ms, disabled animation, and ease-in/200 ms. A separate authored reference and native check agree on the intermediate row positions of a 500 ms bounce-in collapse at 200 and 400 ms, and eviction after it finishes.

Three more exact registrations verify the 20×20 offset of a nested row and that one-second animations beginning on the first and second root clip at y=40 and y=80, never y=0. The native comparisons sample a real mounted stock sliver's retained clip commands at 500 ms. Stock and custom pointer routes were independently rechecked. All 27 targeted native tests passed; the broader animated originals in rendering remain partial.

## Node metadata, insertion, collapse, and pixels

All eight remaining original registrations in `widgets/sliver_tree_test.dart`
passed against the pinned checkout.

- **:61 and :80.** An unassigned parent and its leaf report no
  assigned depth and format `depth: null`; once in the tree, the
  parent formats `depth: root` and the leaf reports depth 1 and the
  parent's identity. The existing numeric Rust depth accessor still
  defaults to zero before assignment. The exact diagnostic strings
  are compared from the owned model before and after a real mount.
- **:570 and :648.** A real pointer tap rebuilds the parent and
  adds the appropriate root or child. Other visible keyed rows
  retain their identities; the closed branch stays hidden. New
  rows get the correct depth, indentation and parent.
- **:723 and :821.** Touching the branch removes its three children
  immediately with animations off, or on completion with animation
  on. The pinned 200 ms control and native runtime both keep the
  animation's children active at exactly 200 ms and remove them on
  the first later sample, 200.001 ms. This matches the strict
  elapsed-time completion check; zero coverage at the endpoint is
  different from removing the retained nodes.
- **:897 and :968.** Both original goldens ran. The authored Flutter
  and required WGPU captures independently check all 400 RGBA pixels
  in each 20×20 view. The first paints red at y=10–19 beneath the
  transparent pinned header. At offset 5 the second row's layout
  starts at y=-5, but only y=0–4 paints inside the viewport. Remaining
  pixels are transparent in both cases.

An authored controller control also uses repeated content. Matching
content searches the shallowest level first, then uses sibling order,
rather than descending the first branch. Hidden nodes can be inspected
without copying their subtrees, and a not-yet-active child has no
assigned depth. Authored controls do not increase the original count.

All three authored Flutter checks and 32 focused native checks passed.

## Active row indices inside an actual toggle callback

With animation disabled, a stock disclosure tap in pinned Flutter
calls the handler with the new expansion flag before rebuilding the
active list. On expand the callback sees the child absent and the
later root at index 1; on collapse it sees the child at index 1 and
the later root at index 2. The changed list is available as soon as
the callback returns.

Incular previously exposed the new indices too early. It now delivers
the callback outside the tree-state borrow before completing the row
transition. A nested toggle of the same branch supersedes the pending
outer completion rather than leaving a stale child or restarting it.
The pinned pointer probe and 30 focused native tests passed. This
adds no original registration credit.
