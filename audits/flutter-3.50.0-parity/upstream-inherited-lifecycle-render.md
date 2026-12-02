# Inherited initialization and physical-shape updates

Reference: unmodified `packages/flutter/test/widgets/inherited_test.dart`
at `ab2912035e160d9cad6306df307576da6128ebdb`.

- **:530**: Flutter exposes a context during `State.initState` but asserts
  if it is used to register an inherited dependency there. Incular's
  retained initialization callback only receives its revision handle. A mounted
  native test confirms it initializes exactly once before reading the scoped
  value in the build callback, then reacts to a provider change without running
  the initializer again. The native lifecycle prevents the prohibited lookup
  rather than raising Flutter's runtime assertion.
- **:578**: The same mounted element and render object update from a white
  rounded rectangle to a radius-20 beveled outline, a hard-edge clip, and
  finally a radius-8 continuous outline with a blue elevation-5 shadow and
  an isolated antialiased clip. The native test inspects emitted fill, clip,
  isolation, and shadow commands. The elevated save-layer case used to paint
  the backing outside the isolated group in Incular. It now composites only
  the shadow outside and fills the backing inside the group, so the edge
  is covered once. Incular still uses an offset Gaussian approximation
  for Flutter's ambient and spot shadow; this test does not compare kernels.

Both exact Flutter registrations passed. The native render test, its five
physical-layer neighbors, and both retained-state tests passed serially.
The authored Flutter probe and actual WGPU Vulkan readback also agree on
an elevated fractional beveled shape: ordinary anti-aliasing exposes red
backing at the edge, an isolated clip removes red leakage, the center and
distant background are white, and a nontransparent shadow darkens pixels
outside the clipped silhouette without painting the source mask itself.

## Dependents that are removed rather than rebuilt

The unchanged `framework_test.dart:1448` passes. In the native
fixture one mounted state reads values 1, 2, and 3 once each. At 3
it moves under a new SizedBox slot without a new state allocation;
the retained trace reports deactivate and adopt. Publishing 4
while removing the dependent yields deactivate and discard, one
state drop, and no new dependency read or rebuild.

## Ancestor queries from disposal

All seven unchanged `dispose_ancestor_lookup_test.dart`
registrations passed. The paired `:140` checks that ordinary removal
calls the cleanup exactly once, does not throw, and does not call
cleanup again on the next frame or on host destruction.

Flutter's other six cases assert at runtime when the disposed
state calls through its old context. In Rust, a `BuildContext` is
borrowed for the live callback and the cleanup value is independent
of it. The focused compile-fail fixture attempts to keep that
context to perform each of the six equivalent reads in `Drop`.
The compiler rejects the escaping borrow. This typed prevention
is recorded as partial rather than claiming parity with Flutter's
runtime exceptions and their diagnostic paths.

## Asking whether the exact provider is observed

The unchanged `framework_test.dart:1967` returns false before registering
an inherited dependency and true afterwards. The mounted native control
does the same through `BuildContext::depends_on_provider`; resolving the
provider snapshot alone is not a subscription. The recorded subscription
also remains inspectable between builds. A separate native fixture
observes the inner of two equal-valued providers, and never confuses it
with the outer ancestor. The query inspects existing sources without
registering a new source or invalidating any consumer.

## Static scopes and paint-only rebuilds

A pinned Flutter layout probe rebuilds the same Directionality
with a recolored child. The mounted render proxy performs no
additional layout and keeps its identity. Changing the text
content subsequently does remeasure it.

Incular previously sent every updated static scope through its
layout-builder's geometry pass, even if only a descendant's ink
changed. Static wrappers that have already been laid out now
reconcile their latest declared child before the frame consults
its layout cache. The child decides whether layout is necessary.
Constraint-dependent or newly mounted builders, and descriptors
discovered during layout, keep the ordinary materialization path.

The native controls batch two wrapper edits, keep the final ink
and the exact same shaped cluster allocation, and then confirm
that changed text still updates the measured bounds. A retained
GlobalKey can move between two static scopes in either direction
without losing its element. The foreground-color GPU replay
also covers updates that reconstruct the enclosing Directionality.
These authored lifecycle checks add no upstream registration
credit and are not a timing benchmark.

The pinned probe and 53 focused native checks passed, including
the rebuilt-scope GPU replay, focus scope removal and topology,
and the inherited scroll behavior regressions.
