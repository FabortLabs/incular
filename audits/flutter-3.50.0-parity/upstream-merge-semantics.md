# MergeSemantics boundaries and input focus

Pinned `widgets/semantics_merge_test.dart` :16, :102, :144 and :199
passed. The mounted runtime pairs the first three originals:

- :16 alternates separate, merged and separate containers. Their
  labels are `test1`, `test2`, then `test1\ntest2`, then `test1`,
  `test2` again. The merged graph has one leaf and the restored
  graph has two again.
- :102 keeps the implicit selected flag on the single merged node
  together with the labels from its two real descendant containers.
- :144 preserves the link URI, button/link flags, label, enabled
  state and focusability, with both tap and input-focus actions.

The last native case previously lost focus state through the merged
boundary. An exposed merged input-focus action now selects the live
descendant focus node. The mounted control also invokes tap and focus,
observes the actual keyboard focus, and verifies that the published
focused flag updates without changing the merged node's identity.
The authored Dart probe covers dispatch on Android and the absent
focus action on iOS, while iOS retains the focusable flag. The native
test also switches platform after focus to ensure removing the
action does not make the input lose focus.

:199 is now paired with a mounted callback that routes configurations by
their actual value. The lone value-only child merges upward while the two
label fragments form the selected sibling group. The enclosing merged
publication contains one leaf, label `Room Height\nheight\nfeet` and
value `123`. Ordinary implicit label merging still does not absorb
value-only fragments unless a delegate explicitly routes them.

Three paired native tests, both authored reference variants and 35
adjacent focus, role, custom action and activation tests passed.

## Live disclosure actions

The mounted native merge previously kept its descendant's collapsed
state but dropped the expand action. A pinned Flutter probe observes a
single node with label `options`; changing just the callback keeps the
same node but dispatches to the new handler. Expanding withdraws
`Expand` and publishes `Collapse`. Blocking the action does not
remove the label or collapsed state; removing the callback and state
leaves neither action published.

Incular now borrows disclosure actions only for explicit merges and
resolves callback ownership from live, visible contributing descendants.
The mounted test verifies stable node identity, unchanged revision for
a callback-only replacement, the same handlers called in sequence, and
rejection of blocked and removed action requests. Implicit merges and
standalone actions are unchanged. The authored fixture adds no original
registration credit; 34 focused native merge and semantics tests passed.

## Explicit clipboard handlers

A pinned Flutter trace and mounted Rust fixture check independent
application-provided Copy, Cut, and Paste callbacks on a merged child.
The original native frame omitted these actions even though the child
supplied all three. Both frameworks now expose them on the retained
combined label, execute the right current handler, withdraw the actions
while blocked, and remove them when the callbacks are removed. The
native fixture also rejects a stale request and does not change the
semantic revision when replacing only the handlers. This does not
transfer an editor's implicit clipboard privileges to a merged parent.

The probes record callbacks without a real system clipboard. The three
adjacent editor cases still use a memory clipboard and verify read-only,
obscured text, focus, and passive reads. The authored Flutter probe and
31 focused native tests passed; no original registration was added.

## Adjustable slider values and actions

The authored pinned and native comparisons mount one merged
`Volume` node with an explicitly annotated slider descendant.
At 40%, assistive clients read current/next/previous values of
40%/50%/30%. Dispatching Increase and then Decrease changes the
actual model from 40 to 50 and back to 40 without replacing the
semantic node. At each step the three fields preserve their own
pronunciation attribute ranges. Blocking actions leaves the
values readable but withdraws both callbacks; a stale action
cannot change the native model.

The previous retained summary discarded the current slider value.
It now keeps the explicit slider role, takes missing range text
from the descendant, and resolves adjustment callbacks from the
same visible descendants used for publication. The explicit
merge does not add keyboard fallback actions of its own. The
authored reference and 51 focused native merge and action tests
passed, with no new original registration credit.

## Screen-reader focus lifecycle notifications

The pinned authored test sends accessibility focus gain and loss to
the merged node itself. Both callbacks go to the current descendant
without changing keyboard focus or the public semantic node ID.
Replacing only the callbacks uses the new handlers. Blocking user
actions on the descendant leaves these platform lifecycle events
available; removing the callbacks retires both actions.

Incular previously omitted the two actions from the merged node.
It now advertises and resolves only explicitly bound lifecycle
callbacks through the same visible descendant route. This does not
grant tap, clipboard, or other blocked user actions. The reference
probe and 24 focused native dispatch, merge, and focus checks passed.
The authored case adds no upstream registrations.

The follow-up keeps an outer Semantics scope mounted while switching its
whole-group user action block. In the blocked frame the same merged node
dispatches both focus notifications but rejects activation. Before
blocking and after release the actual tap callback runs again; no stale
focus callback survives its removal. The expanded pinned probe and
14 focused runtime merge checks passed without another production change.

## Explicit input focus requests

The separate pinned authored probe places the real keyboard FocusNode
outside the merged subtree. The merged node borrows an explicit
Semantics.onFocus request from its descendant; it dispatches to the
current callback, which gives the external target real primary focus.
A blocked descendant and a removed callback both retire the action
without disturbing the current focus. These are user actions, unlike
the independently retained accessibility focus lifecycle notifications.

Incular previously omitted the merged explicit Focus action. It now
uses the existing live bound-handler path without promoting implicit
focus from unrelated widgets. The pinned case and 25 focused native
focus/merge checks passed; this adds no upstream registration credit.

## Explicit reveal requests without a viewport

The pinned authored fixture installs a real render object's explicit
show-on-screen handler and sends the reveal action to the merged ancestor.
Replacing that handler changes which callback runs without replacing
the semantic node. Blocking it or removing the registration stops
the callback. Neither case depends on a scrollable viewport.

Native previously omitted the explicitly contributed reveal action
when merging. The same visible, live bound-handler route now handles
it. This does not create an implicit scroll target where none exists.
The pinned case and 26 focused native merge, action and focus cases
passed. This authored probe does not change upstream coverage.

## Explicit text-editing and scroll-offset payloads

A pinned Flutter render object contributes seven explicit handlers. Through
the merged node, the current handler receives the replacement text, a
reversed selection across an emoji, four cursor directions with their
extend-selection flags, and both full-precision scroll coordinates.
The native comparison selects the same substring using UTF-8 byte offsets
rather than Dart UTF-16 offsets. The native interface also rejects
non-finite scroll coordinates.

Incarnations with callbacks replaced, blocked, or removed keep the merged
node and its labels. The callback-only replacement does not publish a new
native tree revision. No command is delivered to blocked or removed
callbacks, and dispatch does not transfer keyboard focus. This only routes
explicit handlers; it does not add implicit editor or scroll capabilities
to an unrelated node. All 38 focused native cases and the authored reference
passed. No additional upstream registration credit is counted.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe \
  merged_text_editing_actions_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_upstream_merge_semantics --test flutter350_semantics_configuration \
  --test flutter350_ordinary_semantics_action_inventory \
  --test flutter350_custom_painter_actions --test flutter350_sliver_semantics_actions \
  -- --test-threads=1
```

## A labelled group containing one real editor

The authored Flutter probe uses a focused EditableText below a merged
label. The one published node reports the field flags and live value.
A replacement, explicit range selection and cursor motion reach the editor
through that node. Moving focus removes SetText; a stale request is ignored.
A later model update still changes the published value without moving focus.

The native host comparison exercises the same sequence through the
application's accessibility projection and dispatch. Previously the group
was a generic container without the editor's identity or actions. One
unambiguous, visible field now supplies its ordinary role, safe value and
selection metadata, with editing actions admitted from its current field
configuration. The runtime checks the real target's focus. A field's
content or focus changes invalidate its published merged owner even when
the absorbed descendants had no node of their own to update. Explicit
handlers still take precedence.

The native negative controls preserve password masking and reject ambiguous
edits when one group contains multiple fields. Multiple-editor resolution,
editable spans with independently accessible fragments, and implicit
clipboard actions are outside this case. This is an authored comparison,
not additional coverage for an upstream registration.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe merged_live_editor_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_multi_view_binding --test flutter350_upstream_merge_semantics \
  --test semantic_set_text_user_edit --test flutter350_password_editor_semantics \
  -- --test-threads=1
```
