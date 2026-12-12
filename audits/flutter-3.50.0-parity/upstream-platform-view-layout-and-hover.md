# Native view placement and hover at the host boundary

Five pinned rendering originals pair against the retained Runtime's
actual placement and pointer commands. The view fills the largest
allowed 100 × 100 size after a constraints change, even when the
minimum is only 50 × 50. Before layout, neither an initial mount
nor a controller replacement sends placement. The first laid-out
frame reports the origin and the 800 × 600 size exactly once to the
active controller, after creation.

The hover pair starts with device add, moves at (10,10) with no
buttons pressed, and removes the device. The active controller
receives the move at that local position. Both pinned hover
registrations use the helper's default mouse device, including
the one titled “touch hover”; these matches do not claim physical
touch hover. The existing native lifecycle control also passes.

These checks use the host command boundary, not a real Android,
UIKit, or AppKit view. Accessibility-tree grafting, native
compositing, and host-specific gesture protocols remain separate.

## Empty layout defers creation; touch routing uses local coordinates

Pinned `widgets/platform_view_test.dart:151,353,396,448,496` passed.
The native baseline created and placed an embedded view at zero size.
Runtime now waits for both local layout dimensions to be positive.
A measured view clipped entirely out of the viewport still creates,
but its placement is hidden. A view disposed before its first usable
layout never reaches the host. Collapsing a created view hides it
without a zero-size resize; restoring it uses the same view ID.
The authored Flutter channel fixture confirms that creation does not
run for either empty axis and happens only once after layout grows.

The mounted runtime dispatch checks actual touch paths and host events:
transparent forwards only to the underlying sibling, translucent
forwards to both, and opaque forwards only to the platform view.
The translated 200×100 slot receives down and up at local (40,40)
for the original global (50,50) gesture. Fourteen focused native
tests passed. These cases match the normalized host boundary; they
do not certify native view drawing or gesture-arena arbitration.

## Initial direction travels in Create

Pinned `services/platform_views_test.dart:377,399` both passed.
Although :399's title says "after creation," both implementations set
the direction before calling Create. A host therefore sees the final
direction in the creation payload, not a transient earlier direction
followed by an extra command. The retained controller now folds any
pre-issuance change into its queued Create. The separate authored
Flutter and native controls explicitly change an already created
view: it receives one direction command and an identical repeat
sends nothing. Five focused native controller and hit tests passed.

## A losing platform view never receives a contact

Pinned `widgets/platform_view_test.dart:632` passed. Starting a touch
at (50,50) and dragging vertically to (50,150) gives the parent one
drag start and the Android mock host no motion events. On the retained
baseline the drag started, but the embedded host also got Down, Move
and Up. The mounted surface now buffers view-local samples while
ownership is unresolved, drops a losing contact, and flushes a winning
contact in order. Later samples forward directly; hover remains
independent of the arena.

A separate authored AndroidView channel fixture and matching mounted
native control both show that when a parent also competes for a tap,
Down is not delivered while ownership is unresolved. At Up the first
unresolved entry, the embedded child, receives both buffered samples
and the parent tap does not fire. Twenty-one focused runtime, controller
and hit-path tests passed across the two runs. Custom recognizer teams
and native Android, UIKit or AppKit host integration are not paired here.

## A winning stream reaches the host through release and rebuild

Pinned `widgets/platform_view_test.dart:318,824,871` and 14 focused
mounted-runtime cases passed. An uncontested platform view receives
Down and Up at local (50,50). If a parent starts with both vertical
drag and long press but lifts without moving or holding, the view
receives neither sample until release, then gets Down and Up in order
and neither parent gesture starts. Rebuilding the same mounted view
after a Down and an out-of-bounds Move keeps the accepted stream
alive: Up goes to the same view at the same out-of-bounds local
position, and rebuilding itself sends no spurious host command.

## The platform gesture team hands winning contacts to its captain

Pinned AndroidView originals at `widgets/platform_view_test.dart:664,722,773,924,999`
all passed. A matching vertical recognizer beats the parent when the
first slop-exceeding move arrives. On a hold, the embedded contender's
500 ms deadline wins against its parent's identical deadline, as it
was registered first. The initial native run was red here: it
processed equal-time mounted deadlines before the child. Strictly
earlier mounted deadlines still run first.

The tap, drag and long-press factories participate without requiring
callbacks. A winning child recognizer hands the buffered contact to
the platform captain, not to its own winning callback. An eager
recognizer claims on Down; device and button filters still allow a
competing parent drag to win. Rebuilding with an opaque-to-translucent
hit change keeps the same recognizer set and calls its factory only
once, even if the factory value is rebuilt. Thirty-eight focused
native runtime, hit-path, raw semantics and drag-arbitration tests
passed. UIKit/AppKit accept/reject messages and Android embedder ID
latency hints are not covered by this normalized host boundary.

## Embedded focus selects and clears the exact native text client

Pinned AndroidView tests `widgets/platform_view_test.dart:1084,1133,1186`
passed. The new host events distinguish view creation acknowledgement
from native focus. An opted-in focus node takes focus from a mounted
framework sibling on a matching native callback. The host receives
`SetTextInputClient` with that exact view ID, not a framework editing
client. When the sibling retakes focus, the host only gets `ClearFocus`
for that ID. Invalid or detached focus targets and duplicate callbacks
do not steal framework focus or emit extra commands.

A separate Flutter AndroidView channel probe and its native control
delay creation: an early focus message can update framework focus, but
the text-input command waits for a post-creation focus transition.
Acknowledgement itself is not a focus transition. The retained host
boundary also keeps live creation acknowledgements across a temporary
zero-height layout. Thirty-four focused mounted runtime and ordinary
text-input checks passed. These are mock-host protocol results, not
Android IME or real embedded view integration.

## Native view semantics keep their leaf and geometry through creation

Pinned AndroidView `widgets/platform_view_test.dart:1035` passed. The native
baseline had no semantic boundary for the mounted view. The retained
platform surface now reserves a childless leaf before creation. For a
200×100 view bottom-right in an 800×600 window, its local size and
(600,500) transform match Flutter, and its projected bounds are
(600,500,200,100). Initially the leaf has no native platform view ID.
The creation acknowledgement publishes the ID on the same leaf, switches
semantic hit testing to transparent, and does not run layout. The
normalized mobile accessibility projection sends the new ID on the same
native-facing node, with no removal. Disposing the original view clears
the ID if the surface is still mounted.

Forty focused mounted view, hit-path and semantics-activation cases
passed. The projection payload is verified; attaching a real Android,
UIKit or AppKit accessibility subtree is still not implemented by the
stock host.

## Common surface gesture parity and factory lifetime

Pinned `widgets/platform_view_test.dart:976,3358,3391,3429,3463,3502,3540,3566`
all passed. The common surface uses a fake controller directly, without
an Android motion codec; the mounted native fixtures similarly observe
the raw host command stream. They verify parent drag rejection,
child drag acceptance and all three samples, buffered release after
the competing hold withdraws, continuity of an accepted stream across
rebuild, and eager dispatch before the first Move.

A normal rebuild with the same recognizer types keeps one factory
construction; removing and remounting the common surface constructs
a new recognizer with the same controller. The Android-style
replacement also disposes the old view once, creates a fresh ID, and
accepts a fresh pointer stream with the same recognizer type. All 27
focused native view tests passed. These cases do not claim equivalent
platform-view layer compositing.

## AndroidView owns host creation, direction, identity and disposal

Pinned `widgets/platform_view_test.dart:22,107,224,262,536,585,1316`
all passed. The mounted AndroidView reserves the exact 200×100 box,
issues one Create followed by its placement, transfers UTF-8
`StringCodec` bytes unchanged to the host, and reports the asymmetric
padding offset (10,20). Its creation callback fires once on host
acknowledgement, not on request or a duplicate acknowledgement.

Rebuilding the same view type retains its ID. Explicit and inherited
direction both start at RTL and send one direction update to LTR for
the existing ID. A different type creates a new view and automatically
disposes the original. Removal sends exactly one Dispose, releases the
runtime record, and late notifications cannot resurrect it. Thirty-six
focused native platform-view and hit-path tests passed.

Pinned `:166` also passed on Flutter, but remains open: it explicitly
observes the old native texture size and a temporary clipping layer
before the asynchronous resize finishes. A host Place command alone
does not verify this behavior. Native texture composition and actual
Android IME plumbing remain outside these protocol results.

## PlatformViewLink holds its placeholder, surface and controller correctly

Pinned `widgets/platform_view_test.dart:3599,3649,3854,3879,3955,3993,4039,4058,4120`
all passed. A new link reserves layout without calling its surface
factory, allowing native hits, or requesting creation for an empty
size. Acknowledgement mounts its surface once; a custom non-platform
widget is also accepted. The same keyed link retains its controller
and factory result across rebuilds, while a different type gets a
fresh ID and disposes the old controller. Pending and ready links
send one disposal, and late notifications after removal do nothing.

The authored Flutter probe and native pair also cover delayed type
replacement. After the first view presents, Flutter retains that
readiness flag: a different type builds its new surface before the
second acknowledgement. Incular now does the same. That later
acknowledgement still wakes the semantic update without rebuilding
the cached surface factory. Native focus and reverse traversal
select the exact view's text input client. On framework focus loss,
the link clears native focus and then selects that view ID again,
matching Flutter's link (unlike AndroidView). Forty-one focused
native platform-view and hit-path cases passed. No physical native
layer compositing is credited for these cases.

## Initial creation carries its geometry and survives lazy eviction

Pinned `widgets/platform_view_test.dart:280,3697,3757,3799,3907` passed.
A layout-deferred link now includes the local 100×50 size and its
window origin (150,75) in Create itself for a centered slot in a
400×200 window, not merely in an eventual Place. The waiting controller
transitions from awaiting layout to creation in flight and settles on
acknowledgement. An explicit layoutless request never emits a second
Create from layout; with an empty slot it sends no Place, accepts its
acknowledgement, and later expands using the same view ID.

A lazy variable-height ListView of 200 pending links jumps directly
5,000 logical pixels. The old placeholders are disposed, new ones
request creation, and no unacknowledged surface factory runs or crashes.
Rebuilding a keyed AndroidView in the same position retains its host ID.
The paired evidence covers the host request and lifecycle, not actual
Android texture or hybrid compositing.

Fifty focused native runtime, widget-controller and hit-path tests passed.

## Focus failure reports preserve the host error and operation context

Pinned `widgets/platform_view_test.dart:1331,1387,4170` all passed.
After the actual framework focus transitions, the host receives
ClearFocus or SetTextInputClient for the mounted view. A failing host
response reports the same ID, operation and original error once, with
AndroidView's distinct clear and set-client contexts or the link's
framework-focus context. AndroidView ignores a missing implementation
(the equivalent of Flutter's MissingPluginException). Fifty-two focused
native view and existing text-input tests passed.

Flutter originals `:1231,1274` also passed, but are not native pairs.
Flutter defaults AndroidView to hard-edge clipping, does not introduce
a layer merely by changing the clip mode at the same size, and only
clips the old texture when it exceeds the new slot during a pending
resize. Incular's current host placement API does not implement that
asynchronous native texture composition.

## Controller creation and focus listeners retire with the view

Pinned Android service originals `services/platform_views_test.dart:226,264,276,335`
passed. Mounted controllers issue independent host requests, and
creation listeners receive only the exact IDs and acknowledgement
order. Registration does not replay creation, cancellation before
delivery suppresses the removed callback, and duplicate acknowledgement
does not notify again. A view disposed while creation is in flight
issues one Dispose even when disposed twice, never runs its pending
creation listener, and cannot regain focus through a late host message.
Other live views retain their state and focus. All 43 focused native
view cases passed at the command boundary.

## Live hover policy and host-local coordinates

The unchanged :4237 platform-view hover test now pairs. The retained
native sequence is opaque → unchanged → translucent → transparent →
opaque with the original widget sizes and pointer positions. Only the
outer region enters initially. Changing to translucent makes the
inner region enter without moving the pointer. Changing back to
opaque emits its exit, again without a native pointer packet.
Actual moves in the opaque and translucent modes forward only one
local sample; the transparent mode forwards none. Before the fix a
hit-policy-only change did not invalidate the stationary hover path.
Raw input policy changes now do so without fabricating native hover.

The unchanged :1449 and :3346 references also passed. Flutter's
scoped Android controller exposes a point-transformer callback. An
authored [Flutter control](reference-probes/test/platform_view_point_transformer_reference_test.dart)
proves its conversion is (80,100) → (30,35) for a 2× view translated by
(20,30). The real native host command gives exactly the same local
point, visible origin and bounds, but its controller does not expose
the Dart callback as a property. Flutter also adds a PlatformViewLayer;
Incular emits create and placement for the host and no WGPU picture
commands for the embedded pixels. These are two paired API/ownership
differences, not native texture-composition claims.

All 74 focused native platform-view and mouse-region tests passed.

## Resizing the same mounted Android view

The unchanged `widgets/platform_view_test.dart:166` original holds the
native resize acknowledgement after shrinking the mounted view from
200 × 100 to 100 × 50. Flutter keeps its old native texture size while
waiting and paints a 100 × 50 local clip around it. The same view ID
reports 100 × 50 after the acknowledgement.

The mounted Incular comparison uses those same sizes and the same view
factory. It sends one initial Create and Place, and one immediate Place
on the same ID for the shrink, with the centered 100 × 50 placement and
visible box equal. No wgpu clip is emitted; neither a duplicate placement
nor a second creation callback occurs in quiet frames. This is a paired
mismatch: Incular's host protocol has no old-texture resize
acknowledgement or interim texture layer.

A separate control drives the size sequence from :1274 (200 × 200 →
100 × 100 → 50 × 100 → 50 × 50). Those dimensions and one Create are
observed through the native placement interface, but the configurable
mode and pending-texture clip assertions from :1231 and :1274 remain
reference-only. Neither comparison establishes Android device
composition. The focused test target is
`flutter350_platform_view_host_placement` in `incular-runtime`.
