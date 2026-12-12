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

## Text contrast and text scaling

The two pinned MinimumTextContrastEvaluation originals passed. Native
readback uses mounted 14-pixel plain text, the actual retained semantic node
and overlapping transformed paint bounds. Black on white passes and
`0xffeeeeee` on white fails below 4.5. Candidate matching requires the
same text and overlapping laid-out geometry, and uses the inherited
style before the environment's text scale.

The authored Ahem fixture used gray `#888888` on white. A 14-pixel style
scaled 2× and a 28-pixel style scaled 1× rendered byte-identical clips
on each renderer independently. WGPU sampled the same two colors and a
3.5448862152994 ratio. At the 4.5 threshold the 14-pixel style failed; at
3.0 the 28-pixel style passed. This also verifies the exact thresholds
for normal text at 18 pixels, bold text at 14, and the 12-pixel fallback.

The current candidate matcher follows Flutter's plain Text lookup;
rich paragraphs and arbitrary canvas-drawn text are not included.
The authored comparison adds no upstream registration credit.
