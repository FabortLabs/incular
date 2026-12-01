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
