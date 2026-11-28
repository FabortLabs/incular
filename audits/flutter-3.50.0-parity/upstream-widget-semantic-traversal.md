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

The last two originals are partial until their Web branch preserves
physical framework ancestry and provides the equivalent browser
accessibility ownership instead of native grafting. Flutter :2411's
specific descendant-cycle diagnostic and :2495's render object
`siblingMergeGroups` delegate resize were verified only on Flutter
in this batch. The existing native cycle-pruning controls use a
different scene, so neither of those two originals is counted.
