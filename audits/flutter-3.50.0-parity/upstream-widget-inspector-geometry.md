# Widget Inspector geometry

## Collapsed and zero-area inspector targets

The unmodified pinned `widgets/widget_inspector_test.dart:286,587` passed.
Flutter mounts its inspector in a zero-area view and survives a tap on a
collapsed transform. The native counterparts drive the real desktop
`DevToolsState` against mounted retained windows. They check that a
zero-area view has no hit or inspector paint and that a collapsed affine
transform does not expose its three text children to selection. No
design system or networked DevTools client is needed.

## Removing stale hover paint

On a visible target, Select Widget adds its normal outline and label.
Before the fix, moving to a point with no target retained both commands.
Moving outside the native window could also leave the last hover drawn.
The picker now clears its hover on an empty hit, on native cursor leave,
and when a new inspection starts. It retains the intentional
window-selection frame and does not release mouse capture early.
The regression compared actual overlay paint commands and reproduced the
stale outline before the fix. The desktop inspector target passed all
12 focused tests after the fix.

These cases do not claim parity for Flutter's ordered list of all
overlapping inspector candidates or its inspector-specific goldens.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/widget_inspector_test.dart \
  'WidgetInspector does not crash at zero area' \
  'WidgetInspector non-invertible transform regression test'
cargo test --locked -j1 -p incular-desktop --features devtools \
  --test devtools_inspect -- --test-threads=1
```

## Selected outlines stay in their own window

A DevTools selection names a window as well as a widget. Incular
previously ignored that window on `HighlightNode` and painted the
same saved coordinates in every open window. The selection now
resolves in the named retained tree and applies its outline, label,
baseline, padding and clip only there. A foreign clear cannot
remove it. The selected window refreshes live geometry after layout
and drops a target if its generational ID is no longer present.
The exact slot lookup is constant time and rejects oversized IDs;
ordinary frames with no selected target do not resolve a node.

The two-window regression mounts both windows and verifies actual
display lists before and after resizing the selected one, including
no paint leakage to the other window, no change from a foreign
clear or invalid ID, and no leftover commands after clearing the
selected window. All 13 focused desktop inspector checks and six
adjacent widget-tree checks passed. This is independent native
coverage and does not add an upstream registration.

## Long press uses the actual contact

The pinned :698 original passed. The native regression mounts an actual
long-press handler, routes a touch down and up through desktop inspection
and advances past the recognition deadline. Inspection consumes both
packets, and the handler stays silent. With inspection off, a subsequent
hold at the same location invokes that handler once.

The desktop host had passed its last mouse coordinate even for a touch
or pen contact. The production inspection entry now consumes the logical
coordinate from the translated pointer packet. The native test places
the fallback mouse position outside the window and proves the touch still
picks its target, leaves selection mode, and retains capture until release.
All 14 focused desktop inspector tests passed, and the touch case passed
again after removing unused imports. This tests translated native packets,
not a touch digitizer or Flutter's inspector-specific controls.

## Offstage overlays and explicit selection

The unchanged pinned Flutter :727 and :3401 cases passed. The new
desktop regression mounts three actual overlay entries with 94-, 95-
and 96-pixel text bounds. The opaque middle entry keeps the 94-pixel
entry mounted offstage. The real on-device inspector candidate search
finds only the two painted text entries and selects the 95-pixel
candidate first. An explicit selection then drops the old alternatives
while leaving the new highlight visible.

Explicit picks walk retained paint geometry, not the single application
pointer-hit path. Noninvertible transforms and offstage children are
excluded; the two outer logical pixels get priority, then smaller areas
sort ahead of larger ones. Normal application input and the quick
hover path are unchanged. All 15 focused desktop inspector tests passed.
This does not claim Flutter's modal-route candidate filtering or its
inspector-specific raster goldens.

## Destroyed candidates and deep paint paths

The unchanged :1818 reference selection test passed. In the native
fixture, replacing a selected keyed widget removes its old outline
after layout, removes the dead ID from the on-device candidate list,
and does not let a request for that ID select its replacement. The
new widget can be selected normally. The picker checks only the
candidates belonging to the current window, using the retained arena's
generational lookup, without reading each candidate's geometry again.

The explicit-pick traversal now passes the composed world matrix down
each paint edge and carries each result's bounds with its ID. It no
longer reconstructs the ancestor transform for each visited node or
each published candidate. An actual 128-wrapper scene verifies the
picked leaf's dimensions and translated bounds against the individual
geometry lookup. Hover remains on the cheap existing hit path.

This is partial parity for :1818. Flutter lets the test retain the
defunct Element and serialize a diagnostic about it; Incular's
over-the-wire generational ID deliberately stops resolving after the
element is destroyed. The native test checks safe rejection, but
does not claim after-disposal diagnostic serialization.

## Current and nested modal-route scopes

Both unchanged pinned references (:3246 and :3317) passed. A pick
first identifies a current modal route among the paint-visible hits;
if none is current it uses the smallest routed hit. The remaining
candidates belong only to that mounted scope and are sorted by local
area. No application's gesture is invoked by an inspector pick.

The desktop fixture mounts a genuine RouteOutlet with overlapping
text on a still-painted background route and its current popup. The
background text is smaller and would otherwise be offered as an
alternative. A second fixture renders a nested navigator inside an
outer popup and uses the same numeric current RouteId in both
navigators. Matching the retained inherited provider's identity, not
its numeric route ID, prevents the outer popup's text from leaking
into the nested candidate list.

All nineteen focused desktop inspector checks passed.

## Mounted element paths and inspector-visible children

Four unchanged pinned Flutter checks passed: direct service queries
(:1862, :1930), and the corresponding service-extension calls (:3507, :3570).
The native fixture mounts Directionality and a Stack with ordered text
children a/b/c, plus a disabled Column whose second child re-enables a
visible widget. The ancestor query returns the actual path back to the
window's root, raw immediate siblings at each step, the correct index for
b, and no next index or children at the text leaf. The child query returns
a/b/c and the promoted visible widget, and no implementation scaffolding.
Both results resolve to the same retained identities.

A desktop integration test sends both requests through the authenticated
loopback WebSocket and real UI command pump; it verifies response
correlation, path links, and scoped child order. Additional tests confirm
window routing and stale ID rejection. Incular uses window-scoped
generational IDs instead of Dart VM object-group handles. Queries only
read the mounted tree; they do not schedule a frame or subscribe the
caller to tree updates. This batch does not cover subtree serialization,
creation-location metadata, or selection subscriptions.

Focused checks: 23 desktop tests and 18 protocol tests passed.

## Mounted picker sessions and application dispatch

Five unchanged pinned `widgets/widget_inspector_test.dart`
registrations passed: :397, :433, :616, :862 and :1818.

- **397:** enabling and leaving native inspection is safe and does not
  replace the three mounted text elements.
- **433:** the actual desktop interception path consumes both taps and
  pans without invoking an application tap. The native picker selects
  on press and stops after that pick; Flutter stays active and selects
  the pan's endpoint. Explicitly starting each native pick works, and
  the next ordinary tap reaches the application.
- **616:** vertical and horizontal inspector gestures leave the 5,000 px
  list at offset zero. Once the picker releases capture, actual
  application gestures move it by 200 px and back. Native mode ends
  with the consumed pick, not Flutter's in-app exit button.
- **862:** native alternating selections resolve their target labels
  in two actual retained windows, and capture never intercepts the
  other window. Flutter's fixture instead mounts two inspector widgets
  inside one application tree with a shared selection service.
- **1818:** a defunct selection clears, cannot acquire a reused ID, and
  returns an explicit lookup error. An invalid later request does not
  clear a separate valid selection. Flutter accepts the retained
  defunct object for serialization and clears selection if explicitly
  asked to select it again.

All 27 focused desktop inspector tests passed, including the protocol
round trip with a writable temporary discovery directory. Two older
overlay fixtures now edit the actual mounted Padding node rather than
assuming the app root is the editable node.

## Explicit selection and typed property requests

Pinned :1779, :1910, and :3551 passed. The native tests exercise the
same observable selection transitions by stable ID: an invalid request
does not change the highlight; A to B changes its geometry; selecting A
again and repeating A does not wake application build, layout, or paint.
Flutter also accepts raw Elements and RenderObjects and exposes a
selection-changed callback. Native remote requests accept neither raw
object and report invalid IDs as typed errors.

The native direct and authenticated protocol requests return actual
text and explicit LTR direction for matching mounted Text descriptors.
The tests compare typed scalar values, check unique property names and
read live layout geometry without waking the application. Flutter
returns a detached Diagnosticable's full property list, whose values
are referenced by VM object-group IDs. This is a paired API difference
for both property paths, not an assertion that native has those object
lifetimes or full property inventory. All 29 desktop inspector tests
passed.

## Transformed selected-box pixels

The unchanged `widget_inspector_test.dart:810` recreated its local
800 × 600 golden. The selected 50 × 100 box under the exact
translate/scale/translate transform covers x=430..469 and y=270..349
inclusive, all 3,200 pixels in that highlight band. The selected center
is (186, 98, 155, 255).

A real native pointer pick at (450, 310) yields bounds (430, 270, 40, 80).
The selected display list uses those exact bounds, and the headless
wgpu Vulkan readback changes exactly those 3,200 pixels in the sampled
band. The grey background and the white point just outside the
selection remain unchanged. The native center is (192, 107, 119, 255)
with Incular's different diagnostic brush. This is a paired visual
difference for inspector styling, not a geometry mismatch. Selection
does not wake application layout, and the native test verifies both
the display list and, when requested, pixels.

## Layout Explorer reads retained flex parent data

Seven exact pinned registrations selecting Layout Explorer nodes ran
unchanged. Incular's inspector now reports the flex slot on the live
`Flexible` and the render child it wraps. A regular box inside alignment
or inside the drawing child does not inherit that slot. Before this
change the parent inspector also missed flex supplied through an ordinary
Builder, even though the layout had allocated its space correctly.

The native fixture measures a centered 800 × 14 row at local offset
(0, 293), with a loose flex child measured at 14 × 14 under the original
0–786 width and 0–600 height constraints. Fixed-size boxes isolate the
geometry from platform fonts. The retained row reports flex 1/loose
even through the Builder; the selected child's typed layout data carries
the same values. The Inspector Layout tab displays the new field. The
Rust protocol uses typed retained layout reports instead of Dart's
serialized render classes.

The non-flex omission (:5465) and safe stale-generation lookup (:5439)
match observable behavior. For the latter, a detached selection returns
no native details without throwing, and cannot resolve to a replacement
that reuses its arena slot. The flex data registration (:5503) is paired
with a typed-protocol difference. The regular-box original (:5390) is
now paired with that same wire difference. The pinned original ran
unchanged, and the native fixture uses the pinned FlutterTest font on
the actual two text children. It verifies that the Row's render is a
horizontal flex box, its live parent really is Center, incoming maxima
are 800 × 600 with zero minima, size is 800 × 14, local offset is
(0, 293), and there is no flex parent slot. A repeated inspection
does not run layout again.

Before this change, the inspector mislabeled Center as Align and a
local child survived replacing one with the other. The authored
life-cycle test confirms Flutter retains the child across same-type
updates but remounts it on the descriptor switch without moving it.
Incular now preserves that identity while sharing the same render
shape. Center's alignment is read-only in the inspector. The two
reference runs and 27 focused native inspector and memory checks
passed. Only :5390 adds an upstream registration here.

Root and nested lookups are checked below.

Both focused native widget targets passed 19 tests. The protocol target
passed 19, including a round-trip and absent-field compatibility check,
and the standalone DevTools UI compiled.

```sh
cargo test --locked --offline -j1 -p incular-widgets --features devtools \
  --test devtools --test devtools_tree_variants -- --test-threads=1
```

## Root and nested layout queries

The already executed pinned :5547, :5730 and :5752 originals have
retained native counterparts. The root explicit View reports 800 × 600
tight constraints, exactly that size and no parent data. The selected
painted leaf of a mounted WidgetsApp returns its unchanged 800 × 600
layout on repeat inspection, without incrementing its layout work.
The native root and leaf reports use typed retained IDs rather than
Dart RenderView and diagnostics-object serialization.

A zero-padding witness at the original nested position under a loose
flex child returns its parent's retained identity, unchanged positive
geometry on repeated reads, and no flex metadata. This case checks the
lookup completes without recursively replaying layout, not equality of
font metrics. All three focused checks passed.

```sh
cargo test --locked --offline -j1 -p incular-widgets --features devtools \
  --test flutter350_widget_inspector_layout_depth -- --test-threads=1
```

## Layout Explorer edits fit, weight and alignment

Pinned :5594, :5630 and :5666 passed. The native Inspector formerly
rejected both the fit and factor edits. Through the retained edit path,
loose-to-tight now expands the same 14 px child to its measured 786 px
allocation and moves its sibling to x = 786; revert restores the 14 px
width. Changing the selected factor from 1 to 3 divides an 800 px row
600/200 instead of 400/400. The edit keeps both keyed identities through
a parent builder rebuild. Negative, fractional and overflowing weights
are rejected without changing the retained result.

The alignment companion changes both properties before the next layout:
the same child moves from the left/center of the row to x = 386, y = 0
and retains its size. Incular applies two typed property edits rather
than Flutter's one compound service method. The fit and weight apply
through the Inspector's ordinary choice and integer editors.

The three focused targets passed 30 native tests.

```sh
cargo test --locked --offline -j1 -p incular-widgets --features devtools \
  --test devtools_edit --test devtools --test flutter350_widget_inspector_layout_depth \
  -- --test-threads=1
```

## Flex occupancy includes gaps and fixed slots

An authored probe on pinned Flutter measures 20 px and 30 px children
separated by a 15 px gap. The second child starts at 35 px in both
layouts. In a 100 px row there are 35 px free; in a 60 px row the
Flutter paint diagnostic reports exactly 5 px of overflow. A factor of
zero is fixed, not an allocated flex share.

The native row previously placed the children correctly but gave the
Inspector incorrect totals. The Inspector retains the explicit zero
factor, includes the minimum gaps in occupied extent, distinguishes
unbounded fixed constraints from an allocated share, and checks overflow
against fixed occupancy like the actual layout. Independently rounded
flex shares cannot create a false overflow. All 31 focused native
Inspector checks passed. This authored comparison adds no upstream
registration credit.

## Candidate cleanup keeps an on-device selection

The pinned `InspectorSelection` registrations :3230 and :3198 passed.
For :3230, the native desktop picker captures a real press and release
where at least two mounted alternatives are painted. Starting and
cancelling another pick clears the alternatives without clearing the
selected widget. Its display list matches the one produced by explicitly
highlighting the same retained node, and the application did no
additional layout. Before the fix the new selection existed only as an
event for an external client; with no client the highlight disappeared.

A successful local pick now commits the same window-specific highlight
as an explicit selection, but does not clear alternatives until the
next inspection. Hover is cleared without releasing the consumed
contact early. Desktop emits a user-pick event rather than exposing
Flutter's shared setter listener. The separate mounted runtime
[selection comparison](upstream-inspector-object-groups.md#inspector-selection-notifications)
now verifies the original five notifications (:3198) without changing
the desktop controller. All 31 focused desktop Inspector checks passed,
including the live session round-trip.

```sh
XDG_DATA_HOME="$(mktemp -d)" cargo test --locked --offline -j1 -p incular-desktop --features devtools \
  --test devtools_inspect -- --test-threads=1
```

## Host picker visibility without an injected widget

Pinned `widgets/widget_inspector_test.dart:946, :4852, :4946` passed.
The native test mounts a real neutral WidgetsApp showing Foo and
captures its complete retained widget ID/type/label list. Starting the
host picker twice and canceling twice keeps that list and the root
builder count unchanged. There is no WidgetInspector element to
inject or rebuild. The end request reports that no new state changed
when repeated. The neighboring native input test verifies picker
gestures do not scroll the actual app. Both focused tests passed.

Flutter :946 disables automatic WidgetInspector injection with a
binding override. Incular keeps active picker state and its paint
outside the widget tree rather than supporting that binding property.
The other two originals additionally assert Dart VM service-extension
notifications (including a repeat enabled write) and a WidgetsApp
ValueListenable observer. The native no-rebuild/host-visibility
comparison is partial for those distinct service behaviors.

## On-device pick reaches the connected inspector

Pinned `widgets/widget_inspector_test.dart:968` passed with
creation tracking enabled. Its tap selects the mounted text's render
object and emits one Dart ToolEvent carrying the creation location.

The focused native test starts Select Widget over the authenticated
loopback protocol. A real translated touch on the painted text emits
one user-selection event for its window and live widget ID. Requesting
details for that ID returns the text's retained render ID and the exact
Rust file, line and column tracked by the widget. This is a paired
difference: Incular sends selection and resolves source through node
details, rather than calling `developer.inspect` or publishing a Dart
VM navigation event. Rust source tracking here is explicit.

## Exiting on-device selection

The five pinned inspector button cases passed. For :1061, Flutter's
in-app inspector stays active after a pick and its Exit button stops
further picks. Incular's picker is a one-shot host overlay, with an
external Stop command and no injected button. Both stop selecting and
return new gestures to the application, but the lifecycle and event
transport differ.

The native desktop regression reproduced an unpaired touch release
leaking to the application when Stop arrived between press and
release. The picker now finishes a press it consumed, including one
over empty space, before handing back later gestures. A window that
closes or loses focus abandons its old capture. All 33 focused desktop
inspector tests passed.

A separate native regression found a second issue: while the picker
drained a consumed press, it also swallowed a later touch and let that
touch's release end the earlier capture. Ownership is now recorded by
window, device, contact and button. A touch that starts after selection
ends reaches the app in full. If two contacts were consumed while
selection was active, the picker drains both independently. A touch
the app already owned also keeps its release if selection starts
mid-gesture. All 34 focused desktop inspector tests passed after this
authored regression; it adds no upstream registration credit.

The other originals verify moving the controls horizontally in both
writing directions (:1121/:1166), changing tap behavior while
selection remains active (:1215), and keeping the buttons above the
system navigation inset (:1297). Incular has no corresponding
in-window toolbar, so these four remain reference-only.

## Invalid window identifiers do not resolve to an inspector tree

The native read-only diagnostics now share one checked window lookup.
Malformed or stale IDs return `StaleId` consistently across widget,
layer, semantics, runtime counter, work-count and child queries. The
mounted regression verifies that valid reads still return the authored
Padding and its child, and that neither failed nor successful reads
schedule a frame. Eight focused native diagnostics and selection tests
passed. This is a native boundary regression, not a paired Dart case.

## Child details follow the live subtree

The pinned :3593 child-details case passed with creation tracking
disabled. With tracking enabled it failed at :3623 because a Flutter
property had no `valueId`. The native authenticated protocol returns
the four visible children in order and can read each one's real
text, explicit direction and laid-out width. It returns typed
properties on a separate request, not Dart object references.

Pinned :6129 passed with tracking enabled. The native fixture also
starts from the selected sibling's real source location, reads
Padding → Row → Text, reports exactly “Hello, World”, excludes the
centered sibling, and finds no widget children under the label.
Queries use mounted IDs without scheduling layout. All 35 focused
desktop inspector tests passed. Both cases are paired differences in
transport, not claims of identical JSON.

Pinned :3630 passed; its configurable depth for nested property JSON
has no native counterpart, so the mounted child-detail comparison is
partial. Pinned :3689 also passed; the Dart fixture walks a cyclic
custom diagnostic object graph, which Incular's typed property
transport does not expose. That case remains reference-only.

## Widget identities belong to one live tree

Two simultaneously mounted auxiliary windows can have the same
retained slots and generations. Their inspector widget tokens now
also include the complete tree identity without changing the
two-field wire shape. Details and work counters resolve to the
selected window; a window's hierarchy rejects another tree's
widget; closing one window retires only its tokens. The visible
profiling slot label remains local and unchanged.

The actual two-window regression failed against the baseline and
passed after the fix. The protocol round trip also preserves the
full tree and local generation ranges. All 74 focused inspector,
runtime, property editor and protocol tests passed. This is a native
window isolation regression, not an extra Flutter registration.

## A full tree refresh retires missing selections

A native DevTools client regression starts with real selected-node
details from a mounted app. An unchanged refresh retains the
selection and its properties. A truncated refresh also preserves
them: omitting a node is not evidence it was removed.

A newer complete refresh without that widget now selects the
live root, clears the retired details, and requests only the
root's details. Delayed successes or stale-ID replies for the
retired widget cannot overwrite the new details or raise a
spurious error. Older snapshots do not schedule a second refresh.
A stale-ID reply for the actual current selection does retire its
details. The baseline kept the removed child selected; the fixed
transport, tree and connection targets passed all 11 focused
tests. This is authored native regression evidence.

A further transport regression returned newer details before older
replies for the same still-selected widget. Previously the older
success could overwrite fresh data and the older stale-ID reply
could clear the selection. The client now accepts detail responses
only for its latest request in the current selection revision. Old
successes and errors cannot change the panel, while a stale result
for the current request still retires it. All 11 focused client
tests passed; no additional Flutter registration was counted.

## Source-local summary children

Both pinned no-preview summary APIs passed at :2722, along with
the two preview-metadata variants at :2776. With empty project
roots the root remains but has no summary children. Once roots are
configured, the summary keeps the local nodes and follows
Inspector visibility scopes.

The native summary lookup keeps ordinary children queries unchanged.
On a real mounted tree, it starts empty, promotes local descendants
through untracked or other-project wrappers in sibling order, and
honors disabled and re-enabled branches. Switching the project root
reveals exactly the foreign leaf, without a build or layout. The
window-level query rejects stale IDs. All 12 focused native tests
passed. The no-preview comparison is paired with a typed, per-branch
transport difference. The preview variant remains partial because the
native response does not serialize Flutter's preview payloads.

## Scope visibility in full snapshots

All four pinned `widget_inspector_test.dart` full-tree cases (:2813,
:2878, :2944 and :3009) passed with creation tracking. Each original
requires the explicitly enabled widget to appear and the implementation
widget under a disabled scope to be absent.

Incular's full window snapshot had been listing the disabled wrapper
instead of promoting its visible descendant, even though the direct
child query hid it. The native regression first failed with only
`a, b, c, <wrapper>` as the Stack's direct children. The full snapshot
now reports `a, b, c, visible` in order, with consistent parent and
child IDs and no hidden implementation column. The logical ancestor
query still includes both mounted scope wrappers. Snapshot reads
leave the window's build, layout and paint diagnostics unchanged.
All 37 focused desktop Inspector tests passed.

This pairs the ordinary full-tree case :2813 with a serialization
difference: Incular uses a typed retained tree and reports source
provenance separately. :2878 is partial because Incular does not
offer an alternate encoding that omits every node's type. :2944 and
:3009 are partial because the full snapshot has no Flutter-style
previews or reduced-detail option.

## Flutter diagnostic transforms and source-keyed work profiling

The unchanged DebugCreator ordering cases :1362 and :1428 passed
with creation tracking disabled. :1428 is explicitly skipped when
tracking is enabled. The tracked :1362 run in the standalone fixture
instead classified its file as already local before the test's own
root registration, so it failed the initial locality assertion and
did not exercise the tracked ordering branch. The three tracked
deep-link originals :1498, :1538 and :1575 passed: Flutter adds the
link only for RenderFlex overflow with a configured DevTools server.

Incular's [typed Flex debug reports](upstream-flex-semantics-clipping.md#debug-overflow-summary)
are not routed through a Dart error-node transformer or the VM
DevTools deep-link generator. These five originals are reference
observations, not native matches.

The four unchanged profiling originals :4429, :4456, :4502 and :4724
passed with creation tracking. Incular has per-mounted-node creation
metadata, bounded build/layout/paint counters, and opt-in parented
traces. All 18 focused native widget diagnostics tests passed in the
initial comparison.

The focused :4429 and :4502 rerun passed with Flutter creation tracking.
Incular previously produced no Build span when a mounted builder callback
ran without a descriptor replacement. A function item passed as a builder
now mounts and records the actual callback during opt-in Deep profiling,
and an unchanged frame records no extra callback. With three stateful
builders, five invalidations targeting two of them produce one Build
span per changed builder and none for the third. This pairs :4429 as a
typed profiling difference: a Rust function item and retained span are not
a Dart constructor tear-off and VM bool extension. The detailed :4502
comparison, source lookup and repaint cases remain partial. Incular does
not emit Dart's per-file location-ID arrays, aggregate counts by call
site, or expose the Dart extension-controlled event stream.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/widget_inspector_test.dart \
  'ext.flutter.inspector.trackRebuildDirtyWidgets' \
  'ext.flutter.inspector.trackRebuildDirtyWidgets with tear-offs'
cargo test --locked --offline -j1 -p incular-widgets --features devtools \
  --test flutter350_inspector_builder_trace --test flutter350_build_context_phase \
  --test flutter350_inspector_creation_location --test devtools -- --test-threads=1
```

## Live selection survives replacing its old ancestor

The pinned `inspector_selection_reparent_test.dart` replaces a
Padding that owns a globally keyed branch with an Align. The Padding
is gone, but the selected text element and its render object remain
selected and move to their new geometry. Actually removing the branch
clears the selection.

Incular's mounted target publishes the same leaf identity before and
after the move. Its live update batch removes the old ancestor before
updating the moved branch. The client previously removed all descendants
of that ancestor immediately, including the still-mounted selection.
The client now preserves the subtrees explicitly kept alive by the same
batch, including unchanged descendants of a moved node.

The inspector expands the new path, leaves an unrelated subtree view
and refreshes the selected widget's details. An old details reply
cannot overwrite its new position. A later, actual removal still clears
the selection and details. Separate model coverage exercises the protocol's
explicit Move delta as well as the mounted target's Update delta. This
is an authored behavioral comparison, not an extra original registration.

## A pick before the new window's tree arrives

A native regression built two live application windows and picked a real
node from a window whose tree the inspector had not loaded yet. Before
the fix, the selected ID changed but the previous window's properties
remained visible. The client now retires the old tree, properties and
revision together, loads the receiving window's actual tree, reveals
the selected row, and then requests its properties. Delayed replies
from the previous window cannot replace either panel.

Explicitly switching inspector windows also ends the old picker before
requesting the new tree, so the previous application window is not left
intercepting gestures. The transport and neighboring model, tree,
hover, and UI tests passed (37 focused checks). This is native
window-transport evidence and adds no original Flutter case.

The picker also ignores a delayed Stop or selection result from a
different window while a new window owns the picker. The new picker
continues until its own stop result. This preserves the native
per-window input boundary without changing the wire format.

## A streamed replacement of the inspector root

A runtime remount supplies the before and after trees to a live-delta
fixture. A Remove and Insert batch does not identify the next tree root.
Previously the client retained the removed root ID and displayed an
empty tree. It now requests one complete snapshot when the current root
disappears. Repeated deltas and frame telemetry do not start another
request while that snapshot is outstanding.

On arrival the new root and its rows become visible, and selection
no longer points at a widget from the retired tree. This is native
transport regression coverage, not an original Flutter registration.

## A selected widget moves on the final resize frame

In the authored pinned Flutter probe, a 20 × 20 box retains its selected
element, render object, and inspector ID while its window grows from
200 × 120 to 280 × 140. The actual Layout Explorer extension reports
the new offset (130, 60), rather than the previous (90, 50).

The native runtime already computed the same new bounds with an
unchanged tree snapshot. The desktop target sent nothing, leaving the
open Inspector details stale. It now samples the most recently inspected
node's bounds on the existing tree cadence. A geometry-only change
invalidates only that node's details; the client keeps its tree rows and
selection. An unchanged sample generates no repeat update. If the final
resize frame arrives before the cadence allows another scan, one deferred
scan runs without requesting an extra frame or polling while idle.

Coverage is supplemental: this verifies the pinned extension payload
and the native target/client transport, and adds no upstream registration.

A top-left-aligned control keeps its world bounds at (0, 0, 20, 20)
through the same resize. Its incoming maximum constraints still
change from 200 × 120 to 280 × 140 in the pinned Layout Explorer
reply. The native target previously suppressed that update because it
compared only bounds. It now compares the selected element's measured
constraints, size, offset, world bounds, baseline, and clip. That read
uses retained state, not a full details query, and ignores counters so
paint or build statistics alone do not trigger a refresh.

## Live window membership without a redraw

The desktop protocol already named a window-list change but never
emitted it. An authenticated local session now receives one update when
an auxiliary window opens, when that window is replaced in the same
slot with a different generation, and when the replacement closes.
The target reports actual retained membership without rendering a frame
or polling for one. It also releases cached trees for retired windows.

Opening an unrelated window updates the menu without changing the
selected widget or refetching its active tree. Closing the active
window clears its rows and details and requests the surviving window's
tree once. This is native transport coverage and adds no upstream
registration credit.

The client test also injects a dropped-telemetry report in place of
the close notification. It refreshes window membership as well as
the tree. A stale response for the closed window can arrive first;
it does not surface an obsolete error or duplicate the pending
membership request. The eventual target information selects the
surviving window and loads its tree. A direct membership refresh also
purges retired target-side tree caches if their notification was lost.

If two membership requests overlap, the newer reply establishes
which windows are live. A delayed older reply cannot restore a
closed window or issue a new tree request for its reused slot.
The ordering resets at the next connection handshake so a
reconnected client can use a fresh request sequence.
