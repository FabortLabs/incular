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
