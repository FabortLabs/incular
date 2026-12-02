# View root shape and reparenting

The ten original registrations from :19 through :212 in
`widgets/tree_shape_test.dart` passed on the pinned Flutter VM. Eight
focused native runtime cases passed in `flutter350_view_tree_shape.rs`.

Flutter's tree-shape checks separate a root element from an attached
engine render tree and treat View as a distinct render-tree root.
Incular starts with a native render tree, and the ordinary View widget
installs identity and metrics in that tree. A host-owned side window
is requested separately through ViewAnchor. These differences do not
imply that a nested View scope creates another native window.

| Flutter registration | Verified Incular behavior |
| --- | --- |
| :19 | A bare colored root is accepted, has a live colored render sized to 800 × 600, and submits the original color in its display list. |
| :37 | A globally keyed colored render can leave its explicit View and paint directly in the same native tree. Its element/render identity stays stable and the old view scope is gone. |
| :57 | A View under Center is a scope, not another independent render root. Its actual 20 × 20 colored child paints and resolves the nested view ID. |
| :79 | A View can be the primary child of ViewAnchor. The child paints and sees its view ID; an anchor with no requested side view has no active handle. |
| :101 | A keyed secondary View can move below a primary View in the same tree. The secondary and its child's real render identity survive, with the nested view ID unchanged. |
| :128 | The analogous invalid direct argument is rejected when compiling: `ViewAnchor::with_view` takes a View, not a ColoredBox. A valid View argument compiled against the same built crate. |
| :150 | Partial: the separate compile probe also rejects a globally keyed colored Widget in the side-view field. Because that typed descriptor is unconstructible, there is no native equivalent of Flutter's later runtime key transfer into the invalid slot. |
| :171 | A detached anchor at the native root is legal. Its body lays out and the controller neither attaches nor reports a host error. |
| :188 | A keyed anchor can leave its explicit ambient View. Its body and render remain mounted and no longer resolve the removed scope. |
| :212 | A primary View at the top is valid in both engines. The native Container also resolves the primary view ID and completes layout. |

The accepted root and nested shapes and the static side-view rejection
are paired architectural differences; the legal root View control is
a match. This batch does not change production code or claim coverage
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
