# View root shape and reparenting

The ten original registrations from :19 through :212 in
`widgets/tree_shape_test.dart` passed on the pinned Flutter VM. Eight
focused native runtime cases passed in `flutter350_view_tree_shape.rs`.

Flutter's tree-shape checks separate a root element from an attached
engine render tree and treat View as a distinct render-tree root.
Incular starts with a native render tree, and the ordinary View widget
installs identity and metrics in that tree. A host-owned side window
is requested separately through ViewAnchor. These differences do not
imply that a View scope creates another native window.

| Flutter registration | Verified Incular behavior |
| --- | --- |
| :19 | A bare colored root is accepted, has a live colored render sized to 800 × 600, and submits the original color in its display list. |
| :37 | A globally keyed colored render can leave its explicit View and paint directly in the same native tree. Its element/render identity stays stable and the old view scope is gone. |
| :57 | A View under the Center of another View reports one framework error, "cannot maintain an independent render tree at its current location", and mounts none of its content. |
| :79 | A View as the primary child of a ViewAnchor inside a View is rejected the same way. |
| :101 | A keyed View cannot move below another View: the update reports the same single error and its content is unmounted. It mounts and paints again when the next update returns it to the root. |
| :128 | The analogous invalid direct argument is rejected when compiling: `ViewAnchor::with_view` takes a View, not a ColoredBox. A valid View argument compiled against the same built crate. |
| :150 | The separate compile probe also rejects a globally keyed colored Widget in the side-view field. Because that typed descriptor is unconstructible, there is no native equivalent of Flutter's later runtime key transfer into the invalid slot. |
| :171 | A detached anchor at the native root is legal. Its body lays out and the controller neither attaches nor reports a host error. |
| :188 | A keyed anchor can leave its explicit ambient View. Its body and render remain mounted and no longer resolve the removed scope. |
| :212 | A primary View at the top is valid in both engines. The native Container also resolves the primary view ID and completes layout. |

Flutter's `pumpWidget(wrapWithView: false)` is `runWidget`, whose native
counterpart is `Application::with_explicit_views`. The four root cases use
it: a painted widget (:19), a keyed one (:37), a ViewAnchor (:171) and a
keyed one (:188) are none of the types its builder may return, so the
compiler rejects them, on the first build and on every later one. The
compile-fail examples of `with_explicit_views` and `ViewAnchor::with_view`
are there to hold these rejections. Those for the keyed root (:37), the
anchor roots (:171 and :188) and `ViewAnchor::with_view` have not been run
yet, so :37, :171 and :188 stay open until they pass; :128 and :150 rest on
the compile probe above. The looser
`Application::new` and the bare `Runtime` of the table stand for
`runApp` and supply the view themselves.

A nested View used to be accepted as a scope. It is now a build error, so
:57, :79 and :101 match too. Only `Application::new` with a View at the
root is still accepted (`multi_view_binding_test.dart:41`), where
Flutter's `runApp` throws.

All but :37, :171 and :188 count as matches under the
[error-shape decision](upstream-error-shape.md); the legal root View control is
a match. This batch does not claim coverage
of ViewCollection and independent native-window transfer.

## Transferring a child between independent windows

The pinned originals :350, :431, :512 and :570 each preserve the
same global-keyed RenderObject when moving between Flutter views.
The tests cover both directions with both views still visible and
with the source view removed. The two removal test titles do not
match their literal red/green direction; both actual directions
were exercised.

Four native fixtures performed the same operations on two live
`Application` window trees using the identical keyed descriptor.
The destination paints the child, and the source either paints
without the child or stops presenting when closed. In each case
the source's mounted state is released exactly once and the
destination necessarily creates fresh state in its independent
tree. The original window state stays mounted if the window
isn't closed. The native window scopes and actual display lists
verify that no paint or application owner is accidentally shared.

These are paired ownership differences, not successful transfers
of retained native render identity. A global key can reparent
within one native tree but does not transfer a mounted element
between two window runtimes. No production code changed. Four
pinned originals and eleven focused native window cases passed.
The fixture uses application-owned window runtimes rather than
starting desktop surfaces.

## Closing anchored and explicit views

Pinned cases :828, :858 and :920 passed. Native :828 checks that changing
the mounted anchor from a side view to no view drops its mounted content
once, emits one close for its auxiliary window after the runtime's normal
native command drain, makes that ID stop presenting, and leaves the
anchor body painted. Native :858 exercises the corresponding close of
one explicit application window. Its mounted content is released and
its old frame target disappears without dropping the neighboring window.
This pairs the disposal behavior, not the unrelated ViewCollection API.

The original :920 wraps a top-level ViewAnchor in ColoredBox and removes
the wrapper, preserving the side render object. The native baseline
rejected the first root type change by trying to update its old mounted
root in place; the same defect reproduced in both primary and explicit
declarative windows on an ordinary ColoredBox-to-Center transition.

Declarative windows now own a stable, transparent root child slot. The
registered builder, reactive subscriptions, task scope and native window
stay in place while its returned widget can change type in either
direction. Raw mounted-widget updates still require matching types.
After this fix an unkeyed anchor can be wrapped and unwrapped, but it
retires and reopens its side window once per move. An explicitly keyed
control preserves the side window ID, mounted state and paint without
another create or close. The unkeyed retention difference for :920
therefore remains open even though the root rebuild now succeeds.

Forty focused native cases passed across the two window types, anchor
lifetime, window scope and focus, sensitive-content policy, and reactive
teardown. The separate root fix did not change the registration count.

## Implicit view identity and accessibility under wrappers

Originals :901 and :942 passed on pinned Flutter. Native :901 uses a
transparent wrapper in place of the Flutter ViewCollection API, which
is not an Incular descriptor. The live implicit view owner (with no app
key on View), its actual render ID, and the locally keyed SizedBox
child's element/render IDs stay stable through wrapping and unwrapping.
The wrapper really appears above the view and then leaves; layout and
the resolved view ID do not change.

For :942, wrapping and unwrapping retain the same published Hello
semantics node and its owning element/render, and activation by that
same node still calls the real handler each time. The registration
is a paired numeric/ownership difference: Flutter reports node ID 1
under its separate semantic root, while the native independently
allocated tree has the labelled node as its root at arena index 0.
The identity stability behavior agrees within one render tree.
This does not imply transfers between independent native windows.

Two pinned and sixteen focused native cases passed. No production change.

## View scope and BuildContext render lookup

Four originals in `widgets/view_test.dart` passed on pinned Flutter.

- **:78 (partial):** a real builder outside the explicit native View
  sees no view, while its nested builder sees the mounted controller and
  60 × 40 logical media bounds at ratio 2. Incular has no counterpart to
  Flutter's separate parent PipelineOwner enumeration under a single
  widget binding.
- **:170 (paired difference):** native layout callbacks initially run
  parent/body/side in order 1, 3, 2. Once both windows exist, the host can
  supply new constraints and run the auxiliary window first: 2, 1, 3.
  The source test always runs a single Flutter binding layout after
  marking both render trees dirty, and always requires 1, 3, 2.
- **:262 (paired difference):** the new `BuildContext::find_render_object`
  reaches the same explicit view boundary through an ordinary Builder,
  rather than its internal retained builder proxy. Flutter's boundary
  is specifically a RenderView; a native View descriptor is an identity
  scope in the existing retained render tree.
- **:305 (match):** from a Builder inside the primary View,
  `find_render_object` follows the ViewAnchor's ordinary child and
  returns that same SizedBox render. It does not cross to the mounted
  auxiliary window. The raw element-to-render ID API still returns the
  builder's own retained proxy.

A real constraint-dependent LayoutBuilder remains a render boundary. An
unbuilt transparent component returns no object; neither query executes
a builder, runs layout, nor subscribes. Twenty-two focused native
view, host, and window-root tests passed.

## Retained text updates across views

The three pinned `multi_view_tree_updates_test.dart:12,38,92` originals
passed. The native `flutter350_multi_view_updates` tests drive mount-local
state (not merely newly constructed Text widgets) and observe real
GlyphRun output, mounted render text or per-window semantics.

- **:12:** exact Hello → World → World → FooBar sequence. Text element,
  render object and state survive both insertion and removal of a
  transparent SizedBox around the explicit View. Flutter uses
  ViewCollection rather than a layout wrapper. The matching text behavior
  here was checked with a wrapper, not the later native root collection;
  this remains a topology difference.
- **:38:** independent native windows match the exact updates
  (Hello/Hello, Guten/Tag, Guten/Abend, Guten/Morgen). Wrapping the
  second retained View inside its own window does not recreate either
  mounted subtree or change the native window IDs. Unlike Flutter's
  ViewCollection, those two windows do not share one element tree.
- **:92:** separate anchor body and side window update from their own
  state through Schönen/Abend. Moving a wrapper inside the native
  auxiliary View's content leaves its window ID alone but remounts that
  locally keyed content; Flutter's collection wraps the view *outside*
  its content and preserves the then-current Tag. On an unkeyed outer
  reparent Flutter resets the local body and still displays Morgen in
  the side. Native resets the body too, but replaces the side window ID
  and mounts fresh Hello state.

These are paired differences. The three native update tests and four
adjacent retirement tests passed. No production code changed in this
batch.

## Reattaching the same auxiliary view within a frame

The initial unkeyed reparent result above has been fixed for the default
application host. During the owning window's build and layout, a released
side view is parked until the frame exits. A new anchor can reclaim it only
with the identical ViewController. The underlying native window, active view
controller, mounted content and paint survive; a new lease invalidates the
old anchor's handle. A real removal closes the old window at frame exit.
A different controller with the same nominal ID gets fresh state and a
different native window. Custom hosts and out-of-frame releases retain
their existing immediate behavior.

For `tree_shape_test.dart:920`, wrapping and then unwrapping the unkeyed
anchor now keeps the same native side window and subtree on each step.
Neither step submits a native create or close, and the old mounted content
does not drop. This changes that comparison to a match. The explicit-key
control remains stable without renewing its lease.

For `multi_view_tree_updates_test.dart:92`, the unkeyed outer move now
resets the local body to Hello and preserves Morgen in the side, as
Flutter does. This original remains a paired mismatch at its earlier
ViewCollection step: replacing the auxiliary content's local ancestor
is not the same operation as wrapping an independent ViewCollection node,
and the locally keyed content still remounts there.

## Promoting a side view and moving two anchors

The unchanged pinned :218 case displays one colored child, moves the
side view to the top, and then displays one colored child with the old
body absent. The native test does the same through real application
frames: the parent initially does not paint the sample; the auxiliary
window does. Promoting its descriptor puts precisely one sample in the
parent, drops the old body, and sends exactly one close and no creates
on the native command drain. The test pairs the original's visible
behavior, not cross-window element identity (the original doesn't assert
that identity).

The unchanged :628 and :700 cases move the side view to a second keyed
anchor, move the leaf into the ordinary view, then reverse both moves.
Both native cases finish each update without an error, paint the leaf
in exactly the intended window, and preserve the same live auxiliary
window with no create or close. The native leaf remounts at each
cross-window move; these registrations do not assert leaf identity.

The :772 case does assert identity. Flutter retains one render object
while deleting the side view and moving its leaf into the parent.
Incular closes that auxiliary window once and paints the leaf in the
parent. Its mounted-value counter records two starts and one live
instance, so this is a paired ownership difference.

## ViewCollection reference-only topology

Pinned :246, :259, :278, :291, and :311 all executed successfully.
They respectively verify a collection at the root, reject it under a
rendering View, allow it in the anchor's non-rendering side slot, reject
a render-object child, and move keyed views across nested collections.
At this pass the native ViewAnchor took one typed View and
independent native windows were not one non-rendering collection
subtree. The initial root and nesting registrations are superseded
by the mounted checks below. The ordinary render-child rejection is also compared below.
The collection-valued anchor case and movement across nested
collections are also checked below.

## Independent view branches and anchor removal

Pinned widgets/view_test.dart:147 and :197 passed. The native tagged
scope and real application frames show that the ordinary child sees
the surrounding view and its own inherited value. The auxiliary child
sees only its own View ID, not the inherited value from the parent.
Each branch paints its own marker only in its own window. Removing the
side view closes it when the host drains its queued native commands,
while the ordinary child retains the same mount.

These are paired topology differences: Flutter also tests the
pre-View builder's null lookup and visits both children through one
Element. Native receives an already-constructed View descriptor and
uses separate window trees; the side is never an ordinary retained
descendant of the surrounding anchor. All 16 selected native
window, focus, and auxiliary-host cases passed.

Pinned :143 and :332 initially passed as reference-only cases.
The mounted empty-collection check below supersedes :143.
Switching between deprecated and newly allocated engine pipeline
owners remains reference-only. The pinned runApp :18 was rechecked
without changing its previous partial disposition.

## Binding entry points and adopting a root

All six pinned `widgets/multi_view_binding_test.dart` fixtures passed.
One native Application entry point accepts a bare painted root and an
explicit View scope. Both produce a real 800 × 600 child in the primary
window, with the explicit ID visible to that child. The enclosing native
render tree has no independent engine RenderView/PipelineOwner owned by
a Dart binding, and nesting the native View does not create a second
window. This pairs the root-ownership and explicit-view cases :11,
:41 and :70 as architecture differences.

For :25, a native Runtime already holding the explicit view is adopted
into an Application. It paints the original child without remounting
its state, retains both root and child element IDs and the render
object, and preserves the explicit view ID when inspected after
extracting the same runtime again. Flutter instead attaches a new
RootWidget to an existing BuildOwner. This is a paired difference.

The unchanged :75 case accepts an empty ViewCollection from
Flutter's `runWidget`. Incular now also accepts an empty collection
through its public application entry point. The mounted control runs
a real primary frame and verifies no visible content or auxiliary
window creation. Flutter has no implicit view in this entry point;
Incular still owns its existing primary host. This is a paired
entry-point difference, separate from merely constructing an empty
descriptor.

The unchanged :58 case verifies that `runWidget(SizedBox.shrink())`
reports the runtime instruction to wrap the widget in a View.
Incular's distinct `Application::with_explicit_views` rejects the same
bare SizedBox at compile time: the compiler reports that it cannot
convert the SizedBox to `ApplicationViewRoot`. A compiler control using
the same crates accepts a View, an empty ViewCollection, or the explicit
root enum; the ordinary `Application::new` still accepts the bare child.
The misuse is rejected before anything mounts, so :58 matches under the
[error-shape decision](upstream-error-shape.md).

The unchanged :70 and :75 controls also passed. Through the typed
entry point, an explicit View publishes its ViewId to the retained
child and paints in the existing primary host, while an empty
collection paints nothing and requests no auxiliary windows.
Thirty-one focused native tests and the compile-fail doctest passed.

### Collection traversal and render lookup

The unchanged pinned `widgets/view_test.dart:226` and `:281` passed
with no implicit parent View. The same collection element visits three
direct children initially (including view ID 423), then one after it is
updated; a Builder above two Views returns no effective render object.
The native comparison visits the actual mounted elements for the
collection's Stack, not a list of declared views or application IDs.
The same retained Stack visits three member slots, then one; the
remaining primary slot is the same element and still paints. Its
neighbors were native auxiliary anchors, not the actual mounted side
view elements, which live in separate window trees.

Native Builder render lookup deliberately returns that retained
Stack, rather than null. Neither the read nor child visitation runs
the builder. Both registrations are paired differences in topology;
the native test does not imply Flutter's renderless collection
element has an exact counterpart. All eight collection tests passed.

### Positioned parent data across an anchor rebuild

The unchanged pinned `widgets/multi_view_parent_data_test.dart:11`
passed: after a hot-reload-style rebuild replaces the text, its bottom
right remains exactly (800, 600) through the intervening ViewAnchor.
The Incular comparison drives two actual application frames through the
same Positioned / ViewAnchor chain. The only primary-window text node
changes label and grows in width while its bottom-right bounds remain
exactly (800, 600), and it retains its native semantic ID. The side
window publishes its own text, keeps its original window ID, and is not
recreated. The side window supplies its own LTR scope because it owns a
separate tree. This exercises the rebuild from the original, not live
code injection. All six focused view lifetime tests passed.

### Starting without an implicit view

Both pinned `widgets/multi_view_no_implicit_view_binding_test.dart`
fixtures passed. :15 toggles the Dart test harness's implicit-view
property and stays reference-only. :27 confirms Flutter refuses
runApp without that view and recommends runWidget.

An actual native offscreen Runtime has no implicitly scoped View.
Its bare root lays out at 800 × 600 and produces real paint with
a null View lookup. Installing a nearby explicit view changes the
lookup to that ID without replacing the globally keyed element or
its render object, and the same leaf still paints. Incular's bare
offscreen Runtime and explicit view do not have Flutter's separate
global binding entry points. The difference is paired on :27.
The targeted native view-tree and implicit-host controls passed.


## A root view collection owns independent windows

Three unchanged Flutter 3.50.0 originals passed: the empty descriptor
(`view_test.dart:143`), a collection at the root (`tree_shape_test.dart:246`),
and rejecting a collection inside an explicit View (`tree_shape_test.dart:259`).

The native empty collection constructs and mounts without content
or auxiliary window commands. This matches the original's constructor
assertion. The application's existing primary host still exists.

A root collection with one primary and two secondary views paints
exactly each view's marker in its own frame. The two auxiliary
windows request their own logical sizes. Reordering all three
preserves the native window IDs and their mounted content; there
are no replacement create or close commands. Removing the first
secondary closes only that window, and returning to an empty
collection removes the remaining secondary and all app content.
Flutter's primary child in its root collection is a separate engine
view; Incular uses the existing primary host and one independent
runtime per auxiliary view. This is a paired ownership difference.

An explicit View ancestor reports one framework build error and
requests no auxiliary window. The error message identifies the
collection rather than Flutter's incompatible element slot. A
separate native control rejects a duplicate view ID before it can
request any window, including two distinct controllers with the same
ID. These tests observe the actual application command and frame
boundary, not a physical desktop window.

The `tree_shape_test.dart:291` original passes by reporting a mounted
ColoredBox that cannot attach to a render parent. The equivalent Rust
program cannot put a ColoredBox in the typed collection at all: the
compiler rejects it as a non-View member. A valid View member compiles
against the same crate artifact. This is a paired rejection difference,
not a native runtime error or identical diagnostic.

The root collection takes typed views and groups, not arbitrary
non-rendering child widgets.

## An anchored collection preserves the surrounding view

The exact `tree_shape_test.dart:278` original passed. It puts a
collection in ViewAnchor's side slot. Incular's typed
`ViewAnchor::with_view_collection` mounts the surrounding child once
and creates one independent auxiliary owner for each member.
A mounted test verifies two side windows paint their own colors and
the surrounding window paints neither side's content. Removing both
side views closes only those windows. The same surrounding child is
still mounted and has the same primary focus.

This is a paired ownership difference: Flutter connects the
collection through its non-rendering element slot, while Incular
uses existing native auxiliary window commands and separate mounted
trees. No physical native windows were required for this test.
Eleven focused native view and anchor tests passed, including the
ordinary single-anchor tests unchanged.


## Moving a view across a nested collection boundary

The unchanged `tree_shape_test.dart:311` original passed. It swaps the
direct and nested positions of its two globally keyed views while both
remain visible. Incular's `ViewCollection::with_group` represents the
nested branch. It validates IDs across the whole collection before
attaching any member.

The mounted native test swaps one primary view and one auxiliary view
between direct and nested branches and then swaps them back. The two
frames keep painting the same respective content; the mount counters
stay at one each, the two native window IDs stay fixed, and no native
create or close command is emitted. Nested auxiliary groups also pass
the focused surrounding-body test. A duplicate ID spanning two groups
reports a build error before requesting any auxiliary window.

This is a paired ownership difference: the native auxiliary content
keeps its own mounted runtime rather than moving Flutter render roots
inside one engine binding. Seven collection and six adjacent retirement
tests passed. No physical window presentation is asserted.
