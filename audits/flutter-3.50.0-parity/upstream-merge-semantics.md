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
