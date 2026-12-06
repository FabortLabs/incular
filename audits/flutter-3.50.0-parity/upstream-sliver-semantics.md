# Sliver semantics annotations

The ten pinned Flutter originals at `widgets/sliver_semantics_widget_test.dart:
18,73,114,210,232,251,298,342,386,437` passed.

- **Reading direction (210, 232, 251, 298).** The real retained node
  inherits the ambient RTL/LTR direction. An explicit direction overrides
  it in either direction, as the original assertions show despite the
  test names. All four cases are paired, including the explicit
  directions' two-pane topology and default fields.
- **Reparenting (114).** Two annotations on one sliver previously collided
  on the same generated child ID. The GlobalKey fixture now verifies the
  full two-pane graph and retained node through insertion and removal of
  a nested annotation boundary.
- **Annotation content (342, 386, 437).** The native graph includes label,
  hint, and current value on one node. Independent hints merge in order
  with one newline for both sliver and box annotations. The single
  label, hint and value case is paired across the whole two-pane graph.
- **Disable/restart (18).** The host projection removes the label when
  disabled, schedules a frame when re-enabled, and publishes the fresh
  node with the same direction beneath an implicit-scroll ancestor.
  The native host stays idle once the update is presented.

A sliver viewport with tagged children now projects an outer boundary
and a scrolling pane, keeping the viewport's outer ID and the usual
child IDs. The use of the renderer's reserved anchor IDs changes
neither leaf child IDs nor paint/hit routing.

## Viewport tag scope

Pinned line 73 and its matching Incular target exercise a main-axis
group with a non-semantic spacer and a text sliver. The implicit scroller
does not tag itself, but its immediate semantic child carries the shared
renderer tag. That stays true across an idle frame without ID or
revision churn. A more specific Flutter/Incular probe checks that
`RenderViewport.twoPane` crosses a layout-only padding wrapper and stops
at the first semantic boundary, while an application tag declared on
that boundary goes only to its own child. A separately constructed
same-name tag is not the framework tag.

The pinned line 682 and 735 cases also passed. The retained topology
comparison is described under nested container labels. The original pinned-header tag
transition (`pinned_header_sliver_test.dart:250`) and nested-pane
transform (`scrollable_semantics_test.dart:814`) passed on the reference;
pinned transition and nested reveal results are described below. The empty-viewport transition is covered by the focused pinned
Flutter probe `sliver_semantic_viewport_panes_test.dart` and retained
`flutter350_semantics_tags`: attaching a semantic child splits the
viewport, keeps the outer ID, and only the inner pane accepts
ScrollToOffset. Removing all children retires the inner ID, restoring
the single outer scroller. Reattaching a child allocates a new inner
ID so old native scroll requests cannot affect it. The 38 focused Rust
checks include action routing, native updates, and transformed-cache
regressions under the new layout.

## Merging a hint and a value without merging competing values

Pinned Flutter lines 386, 437, 482, 535, 584 and 635 and the retained
`sliver_semantics` tests compare annotations on both sliver wrappers
and boxes in a lazy list. Two hints join in reading order with one
newline. Competing current values remain separate, and a hint and
one current value merge onto the same node. The exact native check
also covers the two-pane ancestors, immediate viewport tag, empty
action flags and LTR reading direction. All six registrations are
paired; the 17 focused widget tests passed.

## Action replacement, descriptions, and exclusion

All seven pinned Flutter registrations at lines 1170, 1210, 1351, 1393,
1423, 1474 and 1715 passed. The native
`flutter350_sliver_semantics_actions` tests dispatch through Runtime, not
the descriptor closures alone:

- Replacing tap's callback runs the newer function on the same node ID.
  It does not change the semantic revision or republish a native update.
  Adding or removing long press publishes one projection; the removed
  action cannot invoke the stale handler.
- Tap/long-press hints annotate the appropriate standard action without
  exposing an additional invokable custom action. Two named custom
  actions have distinct IDs and invoke only their own callbacks.
- Tooltip, current value, increased value, and decreased value stay
  separate. The increase/decrease actions remain present.
- `SliverSemantics::exclude_semantics(true)` keeps the parent annotation
  and removes descendant semantics only. The box still paints at its
  original 10 px height and receives real pointer input. Toggling the
  option restores the child beneath the same parent node.
- Each of the nine currently supported callback kinds is added, invoked,
  removed, and checked for stale dispatch. Independent copy/cut/paste,
  accessibility focus gain/loss, and set-selection handlers on an
  arbitrary sliver remain open; editor-specific capabilities are separate.

The complete-tree cases now have retained graph checks, including
the outer and inner viewport, meaningful node ID stability, and
exact explicit action sets. See the full toggle and exclusion evidence
below.

## Heading annotation on a sliver's text

Pinned lines 2672, 2702 and 2773 passed. A sliver configured as a heading
previously created an unlabeled heading node while its text appeared on
a plain child. The `sliver_semantics` tests now verify the actual six
labeled heading nodes (levels 1–6) and a non-heading sibling, including
the semantic role. The heading consumes compatible text, not independent
actions: a descendant button remains a separate actionable node.

The same tests reject signed values −1, 0, 7, 8 and 9 in debug builds.
The `flutter350_semantics_heading_geometry` target passed all nine
parent/descendant level combinations in a merged retained graph.
The Dart tests also examine the descriptor directly and absorb a
configuration into a laid-out sliver's metadata. Those heading
and validity assertions are now paired as described below.

## Transformed descendants at the viewport's semantics cache

Pinned Flutter lines 2808 and 2857 passed. The native
`flutter350_sliver_semantics_restart` fixture verifies the actual graph:
a singular fitted sliver removes its nested scroll node but leaves the
800×600 outer viewport untouched. Restoring a positive height creates
the child again, and returning to zero removes it.

The rotated-label case uses the reference Ahem geometry. Labels 1 and 2
are visible; 4 and 5 are cache-only and hidden. Label 3 is outside the
cache and absent, not just hidden. Translating the subtree 30 px brings
label 3 into the cache as a hidden node, then removes it again while
labels 4 and 5 keep their IDs. The two-pane shell, empty explicit
actions and stable idle projection are now verified as well.

Incular had checked the cache at direct sliver children but not their
transformed descendants. The shared window now follows the subtree.
It prunes projected nodes rather than cutting off traversal at a
roleless wrapper. A separate Flutter/Rust comparison with opposite
500 px translations and an intermediate padding box verifies that a
descendant restored to (2, 2) is still exposed. Existing ensured-sliver
and off-cache regressions also pass.

## Reading order through nested axis groups

Pinned lines 1519, 1606 and 1661 and the retained `sliver_semantics`
fixtures cover ordinary and keyed traversal. Unkeyed nested groups read
labels 1–5 in spatial order. The keyed cross-axis group reads 2, 3, 1,
with the keys and text on the same nodes rather than extra unlabeled
wrappers. Nested keyed groups read [5, 4, 3], then 2 and 1 without
flattening the explicit child-node boundaries. Updating the keys changes
the order without replacing the existing labeled nodes.

Incular's named `OrdinalSortKey` represents the key group in the native
fixtures. The ordered two-pane graphs are paired, with arena IDs
normalized. Dart subclass identity itself is not a Rust API.

## Validation result and precedence

Pinned Flutter lines 2538 and 2583 passed. Incular now exposes
`SemanticValidationResult` with `None`, `Valid`, and `Invalid`
in the retained graph. The native sliver suite verifies all nine
outer/inner combinations: invalid outranks valid, and valid outranks
an unspecified result. The merged result is on the single labeled
node. Rebuilding a labeled annotation changes its validation state
without replacing that node's ID.

AccessKit projection reports invalid for either the typed invalid
result or the legacy invalid flag; explicit validity and unspecified
both omit AccessKit's invalid marker but remain distinct in the
portable state. The web mapping uses the same effective invalid bit;
a browser/wasm build was not run here. Flutter's direct render configuration query (2538) and the
labeled precedence case are both paired.

## Blocking semantic user actions

All six pinned Flutter originals at lines 2298, 2341, 2385, 2421, 2453,
and 2494 passed. The new `Semantics::block_user_actions` applies both
to box annotations and to sliver annotations, whose descendants are
physically retained next to the annotation anchor. The native runtime
tests confirm that:

- An explicit group can keep both child labels and withhold their
  tap actions. Requests to the blocked IDs are rejected, while a
  physical tap on the same box still works. Unblocking restores the
  callbacks without replacing either semantic node.
- Two child tap annotations remain distinct even if one is blocked.
  Only the unblocked node can invoke its handler. The explicit/action
  contract matches; Incular's portable reveal action may appear on
  surrounding unblocked nodes.
- When a blocked tap and an unblocked long press have compatible
  annotations, their labels merge in traversal order on the sliver
  node. The blocked tap is not advertised or dispatched. The live
  long-press handler can be replaced without a native tree update, and
  unblocking restores tap dispatch on the same merged node.
- Action conflicts are assessed before filtering blocked handlers. Two
  declared taps still prevent merging even if one cannot execute.

The ten focused action tests and fifteen runtime action/keyboard focus
regressions passed. The original matchers' exact merged action set and ordered
conflicting children are paired in the later inventory check.

## Typed text action payloads

The pinned all-actions case (line 784) passed. The focused Flutter
probe `sliver_semantic_text_payloads_test.dart` and Incular's
`flutter350_sliver_semantics_actions` exercise `SetText` and
`SetSelection` on a plain annotation, without a text editor. The
handler receives multiline Unicode or an empty string verbatim and
preserves reversed and forward base/extent pairs. Replacing the
handlers uses the same semantic node without publishing an update.
Removing them rejects requests to the previously advertised actions;
a blocked callback or an unbound payload kind is not advertised.

All 27 targeted Rust tests passed, including the existing formatter,
on-change, and disabled-field behavior. The complete action inventory is paired below. The isolated
payload and routing checks remain useful regression controls.

### Clipboard and expansion callbacks

The pinned `sliver_semantic_clipboard_expansion_test.dart` probe and
the retained/mobile-projection fixture verify that Copy, Cut, Paste,
Expand, and Collapse invoke only their own registered callbacks.
Replacing handlers retains the native ID without a tree revision;
blocking or removing the actions withdraws their advertisement.
Flutter's low-level `SemanticsOwner.performAction` still invokes a
blocked handler when given an exact ID directly. Incular instead
rejects the stale request at both runtime and adapter validation.

The AccessKit fixture also verifies that switching from Expand to
Collapse preserves the native ID, withdraws Expand, and dispatches
only Collapse. Clipboard actions are verified through the portable
mobile projection, not host clipboard or assistive-technology
integration. The 29 focused Rust checks passed.

### Character cursor callbacks

The pinned `sliver_semantic_cursor_payloads_test.dart` probe and the
matching retained/mobile projection test exercise forward and backward
movement with each value of the selection-extension flag. Both
directions invoke their own current callbacks. Replacement emits no
native update; removal withdraws the two action bits and rejects stale
requests. The 30 targeted Rust tests passed. Host assistive-technology
routing and movement by word are not covered by this slice; neither
word callback is publicly configured by Flutter's SliverSemantics.

### Accessibility focus lifecycle

The pinned `sliver_semantic_focus_callbacks_test.dart` and retained
mobile projection tests distinguish requests for input focus from
assistive technology's gain/loss notifications. The plain annotation
runs the current callback without becoming keyboard-focusable or
moving existing input focus. A user-action block withdraws Focus but
retains both lifecycle notifications. Replacing handlers does not
change the native tree; removing them rejects previously advertised
requests and does not publish a bare unbound action. The existing
keyboard-focus suite still passes (31 focused Rust checks in total).
This tests portable requests, not actual screen-reader event delivery.

### Nested viewport pane transforms

The pinned `scrollable_semantics_test.dart:814` original compares the
inner pane and its boundary through accessibility reveals. A newer
[pinned geometry probe](reference-probes/test/nested_semantic_pane_world_rect_test.dart)
fixes a 1× 800×600 view and fifty 16-pixel rows to check actual coordinates.
Revealing rows 49, 38, 0 and 44 leaves the outer offset at 200, 200, 0
and 120. Both accessibility pane rectangles stay clipped to
(0, 0, 800, 600), while the layout box is 800×800 and translates by
the negative outer offset. Every revealed row has its exact viewport
position and is no longer hidden.

The old native assertion equated the published accessibility pane
origin with the layout origin. It reproduced a failure on the unchanged
base commit, but pinned Flutter also clips the pane to y=0. The native
test now verifies the fixed pane rect, moving layout box, reveal offsets,
and row rectangles separately. No renderer or accessibility behavior
changed and the paired registration count is unchanged. The original,
authored probe, and all 35 selected native checks passed.

### PinnedHeaderSliver pane migration

The pinned upstream case at `pinned_header_sliver_test.dart:250`
and the authored Flutter/Rust pane fixtures compare the header
before, at, and beyond its pin boundary. At offsets 99 and 100 the
header stays in the scrolling pane. At 101 and 130 it is pinned at
y=0, carries the framework exclusion tag, and becomes a child of
the outer pane. Scrolling back to 100 restores its original pane.
The native header, body, and both pane IDs survive every transition,
including a viewport resize while pinned. Scroll actions and range
stay on the inner pane. All 19 focused Rust cases passed.

The upstream case checks a separately tagged render wrapper above
the text node. The portable graph attaches the tag to the first
projected node instead of generating that extra wrapper, so the
case is recorded as partial.

### Scroll collection size and position

The pinned `sliver_semantic_scroll_collection_test.dart` and retained
tests verify that the scrolling pane exposes the full collection size
and first visible indexed child, while the outer boundary exposes
neither. In a 50-item, 50-pixel list, a cached hidden row retains its
node ID as the reported index changes 0 → 1 → 2 → 1 → 0. Pinned
headers do not contribute an index. The same child and collection
metadata reaches the mobile projection without changing its native
scrolling-pane ID.

The GridView comparison reports 31 tiles rather than 11 physical
rows. Scrolling 300 pixels advances its first visible item from 0
to 3, not 1. Scoped ID zero no longer turns headers and other
unindexed sliver boxes into index 4,294,967,295. The 23 focused
Rust regressions passed. These are authored tests, not new upstream
registration sites. Operating-system scroll-event delivery is not
verified.

### Per-sliver semantic paint clip

The pinned Dart overlap probe and retained fixture run on both axes
with reverse on and off. A 20-pixel pinned header leaves one pixel of
row 0 exposed at offset 49. At exactly 50 and at 55, the row is
still in the semantic cache but is hidden behind the pinned header.
The first visible index is 0, then 1; the row's semantic ID persists.
The clip uses the following sliver's own overlap and remaining paint
extent in viewport coordinates, rather than the single viewport-wide
rectangle. The scroll index uses the pre-sort child order: a reversed
viewport can have a different reading order without reporting its
last visible item as its first. All 21 focused Rust tests passed.

### Resizing and persistent header policies

The pinned upstream `sliver_resizing_header_test.dart:401`, paired
authored header probe, and retained tests use a 300-pixel header
after a 100-pixel spacer. The resizing renderer stays in the
scrolling pane at offsets 99 and 100, then moves out at 101 while
keeping the same node ID and 800×300 rectangle. Scrolling back
restores it. A pinned persistent header is excluded even at
offset zero. Incular checks both its fixed and delegate-based
persistent header forms. The 18 focused Rust cases passed.
The upstream resizing case is partial because it additionally
asserts Flutter's separately tagged render wrapper.

Changing only the scrolling-pane tag now updates retained semantics
without rebuilding the header or its children. A retained regression
checks the same node ID before pinning, while outside the scrolling pane,
and after returning to it. Both original no-rebuild regressions previously
reported two rebuilds and now report none. All 54 focused native tests
passed across resizing, sliver semantics, obstruction, and floating headers.

## Declared flags and actual input focus

The pinned all-flags registration at line 934 passed. The authored
focus probe and paired retained check distinguish an unspecified flag
from unconditionally declared false. `focused(false)` and
`focusable(true)` report a focusable but unfocused semantic node.
`focused(true)` reports focused; removing the declaration or setting
only `focusable(false)` removes focusability. The node ID remains
stable, and none of these annotation changes creates a keyboard
target or makes an unbound Focus action executable. The projected
values follow through the portable mobile adapter. All 37 targeted
Rust checks passed in this isolated slice. The combined flags on an
explicit child boundary are covered in the subsequent full-graph test.

### Independent role and route annotations

The pinned authored flag fixture and retained/runtime projection
exercise ten independently settable flags on one semantic node.
Button, slider, link, keyboard key, text field, header, image, route
scope, route name, and exclusive group state survive alongside the
single primary role used by platform projections. Rebuilds withdraw
the flags without replacing the node. Expanded false remains explicit,
and an indeterminate check is distinct from the toggled-only state.
Merged annotations union their independent flags. Route scope requires
explicit child nodes in debug, matching the reference precondition.
All 50 selected Rust regressions passed. Platform role dispatch and
route announcements still have separate verification work.

### Nested container labels

The originally unported tag cases at lines 682 and 735 now have
native fixtures for both nested SliverSemantics and box annotations
in a lazy SliverList. The scrolling pane has one tagged parent
with two untagged, labeled leaf children in reading order. A plain
sliver boundary absorbs its compatible label instead of creating an
unlabeled wrapper and a redundant text node. Explicit child nodes
remain separate. The pinned authored probe and native regression
also verify text replacement, release as an explicit child, and
reabsorption with the same parent ID and stale leaf removal.

All 51 focused Rust tests passed in the initial comparison. The
subsequent typed scroll position and renderer-reveal changes removed
the two extra fields in the default graph. The strict native fixture
now checks empty action/value/hint fields and the exact viewport,
container and leaf edges/tags. Pinned lines 682 and 735 are paired,
with the host's synthetic root normalized.

### Numeric scroll position without fabricated value text

The pinned Flutter probe checks box and sliver scrolling at 0,
220.25, 220.5, and 0 again. Both renderers expose the numeric range
and position with no value string. Incular now exposes the same
typed position without allocating a rounded "offset/maximum" string
each time the scroll changes. Explicit author-supplied values and
the fallback for older untyped projections remain separate. AccessKit
receives the exact fractional position with no fabricated value.
The mobile projection emits a Scrolled event for a changed offset,
not ValueChanged, and retains the pane ID. The 13 targeted Rust
tests include the existing incremental scaling checks. Actual
operating-system event delivery was not tested.

### Default reveal without an extra action bit

The pinned `semantic_show_on_screen_fallback_test.dart` and retained
test each reveal cached row 14 at offset 150 without an explicitly
advertised ShowOnScreen action. The same semantic node becomes visible.
Mobile action validation still accepts the renderer fallback, and
AccessKit exposes and translates ScrollIntoView without adding a
Flutter-style explicit action. Explicit table-row actions continue
to work. In addition to the 12 strict tag and topology tests, 62
focused page, runtime, table and widget regressions passed. The
browser uses the shared capability predicate; a wasm build was not
run here.

### Complete graphs for flags and annotation values

The pinned originals at 251, 298, 342, 934, 1170 and 1423 now have
native graph checks. Each tests the outer boundary, implicit-scroll
pane, and immediately tagged annotation, not just the field in
isolation. The explicit direction wins in both directions. The label,
hint, current value, tooltip, and adjacent range values stay in their
respective fields; only the range case advertises increase/decrease.

The all-flags test checks the two child boundaries for the checked and
indeterminate states, along with every independent role/route flag
and the actual hidden/focusable/expanded states. The toggled-only
annotation absorbs its compatible text even without an explicit
container. The same test checks the unflagged scope and the return
to an explicit child node. These cases are paired; platform route
announcements are not part of the upstream test. All 37 focused Rust
tests passed.

### Complete action inventory and blocked action conflicts

Pinned line 784 and the retained action-inventory fixture both use an
unlabeled sliver annotation around padded text. One tagged semantic
node absorbs the label and advertises exactly the 21 declared actions.
Each dispatch invokes the matching current callback with its payload:
selection base 4/extent 5, text "text", and true for both cursor
extension requests. Focus callbacks leave actual keyboard focus alone.

For lines 2385, 2421, 2453 and 2494, both the nested sliver and box
forms now have strict checks. A blocked tap plus long press combines
the labels and advertises only LongPress. Two declared taps remain
two ordered children, even after masking one callback. The box fixture
uses a lazy list for the merging case and a Column for the conflicting
case, as the originals do. All five registrations are paired.
The 37 focused Rust tests passed.

### Handler replacement, hints, and excluded slivers

For upstream 1210, one unlabeled tagged annotation keeps the same
ID when its tap handler is replaced. No native update is published.
Adding or removing long press gives exactly one update and the
expected action set. The 15 single-handler transitions from 1715
each show their one action, then none again when removed; the
label, direction and ID stay fixed and stale requests are rejected.

The exact 1351 and 1393 fixtures compare the mutually exclusive
tap/long-press hint descriptors and the named foo/bar actions on
unlabeled nodes. A hint does not masquerade as a separately
dispatchable action. The 1474 fixture keeps only the tagged parent
label in the two-pane graph when a nested sliver annotation is
excluded. The companion visual/input test confirms exclusion does
not remove drawing or pointer handling. All five cases are paired.
The 48 focused Rust tests passed.

### Complete graphs for restart and sorting

Pinned line 18 is paired after checking the complete two-pane
projection before and after accessibility shuts down. Disabling
removes all three native records; reenabling requests exactly one
frame. The raw graph restores the viewport tag, which the mobile
adapter intentionally strips from the native payload.

Pinned line 2857 has the exact original visible and hidden label
order and two-pane structure, with one first projection and no idle
update. Pinned lines 1519 and 1606 compare the full sorted geometry
graphs, not only text order: the nested group stays distinct and
ordered [5, 4, 3], followed by 2 and 1, and the cross-axis group is
ordered 2, 3, 1. Native arena IDs and Flutter test counters use
different representations; the visible edges and fields are paired.
All 34 focused retained, runtime and projection checks passed.

### A GlobalKey survives a nested sliver move

The pinned line 114 and retained fixture move the keyed annotation
from under "test1" to under the new "middle" boundary and update its
label from "test2a" to "test2b". The reverse transition removes the
middle node again. A key belongs to the generated semantic anchor,
so both the logical element and semantic node keep their IDs across
the move. The expected tagged two-pane graph, default actions, and
retained tree invariants hold after each transition. All 18 focused
Rust tests passed and the case is paired.

### Direct annotation and renderer metadata

Pinned lines 2538, 2672 and 2702 exercise more than the final semantic
nodes. The native descriptor exposes an absent heading and each level
1–6. The laid-out render sliver exposes absence, validity or invalidity
from the actual annotation builder, and the test verifies that repeated
queries do not rerun that builder. All nine parent/child heading pairs
use the same precedence helper as the retained graph: keep the
parent's level if present, otherwise adopt the child's. These three
registration sites are paired. All 20 focused widget tests passed.

## List annotations and explicit child boundaries

The pinned authored `sliver_list_annotation_boundary_test.dart`
compares the accessibility graph before and after adding a row.
A `SliverSemantics` with the list role, the label "group", and
default `explicitChildNodes: false` has one accessible label
`group\na\nb`, not two independently exposed text nodes. With
`explicitChildNodes: true`, the group keeps its own label and
the two text nodes become its children. In both cases the group
begins 40px down and changes height from 80px to 120px. The
"before" and ensured "after" slivers remain outside the group.

Incular previously dropped both text labels from the default
group entirely. The default now absorbs compatible descendant
text without affecting the explicit-child path. That path is
also now explicitly requested by the existing independent-child
test. Both authored Flutter cases and all 55 focused native tests
passed. The probe asserts sibling membership, not traversal
order: in this fixture Flutter enumerated "after" first, while
the native graph enumerated it last. No upstream registration
credit was added for these authored comparisons.

## Physical drags and the tagged header parent

Both unchanged originals passed: `widgets/pinned_header_sliver_test.dart:250`
and `widgets/sliver_resizing_header_test.dart:401`. An authored pinned
Flutter trace and mounted Rust tests now also use actual touch input,
not programmatic controller jumps. The 100px first child starts at
y=0 and the header at y=100. Both headers reach y=0 after the first
100px drag without being excluded from scrolling semantics. The
second drag reaches offset 120 for the pinned header and 400 for
the resizing header; both are then excluded. The resizing header
keeps the exact 800×300 rectangle throughout, and the labeled node
retains its identity on both implementations.

Both renderers now put the two framework tags on a separate
semantic parent of the visible label. In native layout that parent
is a transparent, stable boundary; its label child does not receive
the exclusion tag. The parent moves from the scrolling pane to the
fixed outer pane only past the threshold. Both identities remain
the same, and the header stays visible.

A paint-only header still contributes one unlabeled tagged
structural node after pinning, with no child and no action. The
separate Flutter and native controls verify that this node is not
omitted or confused with a user-facing control.

A native-only control also changes a static resizing header between
pinned, ordinary scrolling, and floating modes without replacing its
element, label, or semantic parent. The two unchanged Flutter
registrations now match the mounted Incular behavior for geometry
and the tagged-parent relationship. Both originals, four authored
pinned Flutter cases, and 31 focused native checks passed.
