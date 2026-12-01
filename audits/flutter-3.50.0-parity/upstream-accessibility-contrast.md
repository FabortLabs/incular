# Pixel-based accessibility contrast

The six pinned MinimumNonTextContrastEvaluation registrations in
`widgets/accessibility_evaluations_test.dart` passed. The corresponding
native fixture mounts the same 100 × 100 white scene and a centered
50 × 50 control, renders through WGPU, and evaluates readback pixels
together with the retained semantic node. It uses the cloud's software
OpenGL backend through WGPU; the Incular renderer is unchanged.

An opaque black button/text field passes, as does a uniformly white area
behind an unpainted button. Light gray (`0xffeeeeee`) buttons, sliders and
tap annotations each fail at the 3.0 threshold. The readback-derived
ratio is 1.160230471027074. A supplemental disabled control with the same
pixels is excluded. This compares the actual colors, bounds, finding ID
and threshold, not labels or the requested widget colors alone.

The captured RGBA sampler clips fractional pixel bounds to the image,
keeps the pinned column-first mode tie order, compares HSL-lightness
groups using relative luminance, and reports the two sampled colors.
The sampler borrows its input and is not run on the normal paint path.

The capture and three focused sampler/semantic configuration checks passed.
