# Detached render subtree invalidation

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`. All five exact `rendering/reattach_test.dart` registrations passed.

The native fixtures move the same globally keyed retained render subtree between two live parents. Removing the source branch genuinely detaches the subtree for the period between the two updates, and the destination takes back the same render object. The four tests assert:

- A layout invalidation while detached survives reattachment. The same child's measured size changes from 20×20 to 5×5 only on layout.
- A paint invalidation on the detached picture render causes its same painter to execute on the next pass after reattachment. It does not paint synchronously or remain dirty after the flush. Incular can reuse other pictures within the same Flutter-style repaint region, so the mark is on the render that owns the actual tested picture.
- A move with no change in accessible geometry preserves both the semantic node and publication revision.
- A width change from 20 to 30 while detached leaves the old semantic graph unpublished until the attached semantics pass. That pass updates the existing node; one more clean frame does not publish again.

The `compositingBits` original is reference-only: the native tests do not model a raw RenderProxyBox subclass that mutates `alwaysNeedsCompositing` while unowned. In particular, ordinary dirty paint is not evidence of the compositing-bits behavior.
