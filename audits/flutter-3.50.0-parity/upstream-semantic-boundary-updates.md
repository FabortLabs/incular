# Updating between semantic boundaries

Pinned `semantics/semantics_test.dart:408` passed. A real mounted
native boundary and three intervening annotations now publish their
four disjoint actions on one node. The nested boundary retains its
own scroll-up action. Replacing the middle scroll-left handler with
scroll-down and restoring it keeps both semantic IDs; dispatch
delivers the current actions, rejects the stale one, and leaves the
inner boundary separate.

Before the fix, an action-bearing boundary refused to absorb even
compatible argumentless actions with no text. Compatible annotations
can now contribute actions without requiring a label, and a nested
boundary terminates its own branch without vetoing other fragments.
Conflicting actions still remain separate. All 45 focused runtime
handler, sliver, pointer-blocker and semantic text tests passed.

Pinned `:322` is a deliberate paired difference. In Rust the committed child vector is
owned by the retained node. Mutating the caller's vector, by growing
it or replacing its contents at the same length, does not alter
the existing list or its revision. The new vector takes effect only
on an explicit update. Flutter instead diagnoses mutation of its
shared list at run time with error hints and child descriptions.

## Retained node identity on replacement

A direct native regression replaces one node's payload using a
template that carries another node's ID. The retained arena slot,
incremental update, and root keep the first node's identity; the
second is untouched. The old update path could overwrite the ID
inside the retained record even though the arena slot and root
still named the original. Updates now take identity from the slot,
as inserts already do. All 35 focused semantics and accessibility
projection checks passed; this extra regression does not add an
upstream registration.

## Explicit widget boundary changes retain render objects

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
