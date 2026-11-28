# Widget semantics reparenting and named traversal

Five pinned `widgets/semantics_test.dart` cases passed on Flutter's
Linux runner. The native retained tests compare these pieces directly:

- :118 moves a globally keyed semantic subtree
  from under `test1` to under a new `middle` boundary and back.
  The native implementation keeps its mounted element and semantic
  identity, removes the no-longer-used parent, and never duplicates
  the label.
- :2258 and :2330 keep the physical root nodes in their original
  order, while native traversal moves one or two references in
  order under their named parent. The native parent has no
  physical children and the 10×10 targets keep their separate world
  bounds. A second native run with actual actions proves that
  point-based activation can find each original physical target.

## Browser traversal preserves physical ancestry

The same two pinned originals (:2258 and :2330) also passed in
Chrome. The Incular WASM probe mounts both unlabelled scenes and
matches their two or three ordered, non-grafted roots in both
framework traversal and point order. The real browser accessibility
publisher expresses the relation using `aria-owns` rather than
moving the actual DOM children under the named owner.

A browser control exercises that publisher with labelled,
activatable children. It reverses their DOM order using the same
IDs, renames the relationship, removes a child, and then clears
the relationship. The live ownership attribute stays ordered and
has no stale references. Dispatching each child's actual DOM click
through the browser event and retained Runtime invokes the original
callback. The browser probe bypasses unrelated Winit keyboard and
wake callbacks but uses the real accessibility DOM publisher and
action translation.

Flutter :2411's specific descendant-cycle diagnostic and :2495's
render object `siblingMergeGroups` delegate resize were verified
only on Flutter. The existing native cycle-pruning controls use a
different scene, so neither of those two originals is counted.

The Rust WASM library built in the normal web package. The Chrome probe
and 17 targeted native traversal, point dispatch and projection tests
passed.
