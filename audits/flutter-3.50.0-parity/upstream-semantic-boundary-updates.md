# Semantic annotations change without remounting the visual subtree

The four unchanged pinned Flutter registrations passed.

- `semantics_10_test.dart:12`: a dirty semantics boundary may stop being
  a boundary while the branch is excluded. The native keyed explicit
  annotation previously changed from a proxy to its fused child,
  remounting its element. Explicit true and false now use the same
  annotation. The mounted test verifies identity of both element and
  render object, no hidden semantics, and correct descendant labels
  when the branch is shown again. Default, unspecified annotations
  retain their existing fused path.
- `semantics_11_test.dart:12`: changing the deepest label from "foo"
  to "bar" updates through two non-boundary levels. All three nodes
  continue to expose Activate and keep their identities.
- `semantics_5_test.dart:11`: an otherwise empty annotation contributes
  no node, an explicit empty container does, and a labeled sibling
  retains its separate full-size node.
- `semantics_6_test.dart:11`: rebuilding the text behind a semantic
  blocker does not publish obsolete labels or change the foreground
  node. Removing the block publishes only the latest underlay value.

The authored Flutter control traverses the actually published semantics
tree, not the retained render nodes behind ExcludeSemantics, to verify
the exact hide/unhide sequence and render-object retention. All 38
focused native checks passed. No design system is involved.
