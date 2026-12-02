# Detached render subtree invalidation

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`. All five exact `rendering/reattach_test.dart` registrations passed.

The native fixtures move the same globally keyed retained render subtree between two live parents. Removing the source branch genuinely detaches the subtree for the period between the two updates, and the destination takes back the same render object. The four tests assert:

- A layout invalidation while detached survives reattachment. The same child's measured size changes from 20×20 to 5×5 only on layout.
- A paint invalidation on the detached picture render causes its same painter to execute on the next pass after reattachment. It does not paint synchronously or remain dirty after the flush. Incular can reuse other pictures within the same Flutter-style repaint region, so the mark is on the render that owns the actual tested picture.
- A move with no change in accessible geometry preserves both the semantic node and publication revision.
- A width change from 20 to 30 while detached leaves the old semantic graph unpublished until the attached semantics pass. That pass updates the existing node; one more clean frame does not publish again.

## Compositing change during detachment

The exact :107 `compositingBits` original passed. Flutter sets a mutable
render subclass's compositing bit while the subtree has no owner, marks
the child, then paints on reattachment.

The mounted Incular counterpart turns paint isolation on while a
globally keyed subtree is parked between real parents. Its child does
not paint while detached. On reattachment the same child and boundary
render IDs produce exactly one repaint and a new independent translation
layer, with the same 20×20 painted bounds. Turning isolation off during
the return move produces one repaint and retires that layer without
recreating either render object. All eight focused Rust checks passed.

This is a paired API mismatch: Incular changes a checked isolation
descriptor and uses its retained compositor; it has no separate mutable
RenderProxyBox compositing bit or flush entry point.
