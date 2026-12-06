# Backdrop filter widgets

All three pinned Flutter originals in `widgets/backdrop_filter_test.dart`
passed. Incular's `backdrop_group` tests check that the two retained
stages receive the same explicit key and both clear it on rebuild, the
nearest inherited group gives both stages its key, and a childless filter
at zero viewport size lays out to zero without creating a backdrop pass.

An additional native test checks that a configured bounded blur reaches
the flattened scene with local bounds after mount and resize, keeps its
selected tile mode and two sigmas, and stops filtering when disabled.
The layout origin stays local because the retained layer already carries
the placement transform. The 15 adjacent shader/backdrop tests and the
retained-layer reuse test also passed. These are scene and lifecycle
contracts, not screenshot golden comparisons.

## Changing backdrop ownership preserves the clipped editor

The [pinned focus and pixel fixtures](reference-probes/test/backdrop_group_editor_focus_test.dart)
switch between inherited and explicit backdrop keys, a new group, a
matrix, and disabled states while an editor stays focused. Native
previously put only the grouped form inside a builder, replacing the
editor when leaving the group. A retained BackdropFilter now resolves
its group key from the mounted scope only when requested. It publishes
the resolved key on the first layout as well as when the scope changes.

The editor's render, focus, selected range, and keyboard client stay
live, and Backspace still changes `draft` to `dft`. The second test
reads every pixel of a 60 × 20 frame: the translation changes the
red/blue boundary only within the 20 × 14 clip and disappears when
disabled. Both pinned tests, eight focused native checks, and the
required Vulkan wgpu capture passed. These authored checks do not
add upstream registration credit.

## Shared captures and overlapping clips

The [pinned probe](reference-probes/test/shared_backdrop_overlap_test.dart)
halves the red channel of two clipped areas and switches their keys
between shared and distinct. For disjoint clips, every pixel matches
in the Flutter and Vulkan wgpu frames. The native shared-key case
copies 900 source texels instead of 1,800, without changing any
output pixels.

Flutter warns against sharing keys between overlapping filters.
In this unsupported arrangement the pinned Linux test engine
produces red 60 in the overlap with either key configuration.
Vulkan wgpu produces red 120 with one shared key, but 60 when the
keys are distinct. Use distinct keys when the overlap is meant to
receive both effects. The fixture records the difference without
changing the renderer or adding an upstream registration.

## The backdrop Gaussian follows axis-aligned scale

The pinned `scaled_backdrop_kernel_test.dart` keeps an opaque red/blue
background and receiving clip fixed. Scaling just the backdrop stage
2× horizontally or vertically makes its local sigma 2 produce the
same red-channel profile as explicit sigma 4 at unit scale. An unscaled
sigma 2 produces a narrower edge. The retained native fixture exercises
both axes and both the optimized Gaussian and configured blur paths.

Previously, wgpu applied only device pixel ratio. The flattened fast
path now carries the linear placement, and both lowerings map each local
sigma before computing capture margins and running the GPU filter. Pure
translations still create no placement record for the fast path.
The pinned probe and all eight focused Vulkan tests passed. The native
pair compares complete 20-pixel red-channel profiles within each
backend's own renderer, not Flutter versus wgpu channel for channel.

### Quarter turns swap the Gaussian axes

The extended fixture rotates the filter 90° in both directions while
leaving the red/blue background in place. The pinned Flutter profile
matches an explicit blur on the corresponding unrotated output axis.
The native baseline missed the perpendicular edge entirely. An exact
axis permutation now swaps the local sigmas and applies the magnitude
of each placement coefficient before capture and filtering. The
updated Vulkan probe compares both rotation signs, both output axes,
and the optimized and configured paths; its scale controls still pass.

### Full-resolution rotated Gaussian passes

The pinned `diagonal_backdrop_blur_test.dart` uses a 4×4 red source on
black, then rotates an anisotropic backdrop filter around the unchanged
source. Along the 45° blur axis Flutter reads red 42 at (19,19) and
(28,28), with zero at the perpendicular controls. The native baseline
read zero on all four diagonal controls and still blurred horizontally.

For orthogonal placements at full source resolution, wgpu now filters
along the projected local axes. The capture grows by the combined
directional support, the intermediate region grows only by the second
pass's support, and a zero-sigma axis needs no pass. Diagonal taps are
sampled separately, because the weighted-tap shortcut is exact only
along a texture axis. Decal reads transparent texels outside its source.

The pinned probe and required Vulkan capture compare both rotation
directions, the X-only and Y-only equivalents, a blur with both sigmas
nonzero, and a small receiving clip whose red source lies outside it.
The clipped control preserves the incoming blur without changing an
outside pixel. These are directional/coverage comparisons, not an exact
cross-renderer golden. This does not cover rotated downsampling or
bounded diagonal filtering, and adds no original registration.
The pinned probe and ten focused Vulkan backdrop checks passed.

### Shear with one or two active axes

The same pinned fixture uses a horizontal shear of 0.75 and only a
local Y blur. It carries red from the source square along that tilted
direction without filling the perpendicular controls. In the baseline
Vulkan frame those two points along the tilted axis were both zero.
When there is one active Gaussian pass, Incular now projects just that
span; the inactive local axis need not be perpendicular. This covers
both optimized and configured backdrop filters at full resolution.

The two-axis control adds a local X sigma of 2 to the Y sigma of 4.
The pinned Flutter image is brighter along the sheared axis than at
reflected control points. The previous Vulkan samples along and across
the shear all read 12, indicating no projected direction. The separable
passes now use both transformed vectors even when they are not
perpendicular. The optimized and configured Vulkan captures verify the
same directional contrast. Bounded filtering is outside this comparison.
The pinned probe and ten focused Vulkan checks passed.

### Wide directional kernels keep the unblurred axis sharp

The pinned probe also uses a rotated local X sigma of 18. It still puts
red on the distant diagonal while the perpendicular controls stay black.
The native baseline fell back to a screen-horizontal kernel when it
selected a wider stride, putting no red on the requested diagonal.

The wide path now box-prefilters along the active vector before sampling
the Gaussian at a wider stride along that same vector. It keeps the target
grid intact, so it doesn't downsample the unblurred perpendicular axis.
It allocates the prefilter only over the output and projected read halo.
The Vulkan checks cover a second wide axis and a receiving clip that
still reads red outside its bounds, for both optimized and configured
backdrop filters. This checks blur direction and support, not exact
wide-radius Flutter pixels or bounded-filter parity.
The pinned probe and ten focused Vulkan backdrop checks passed.

## A lone backdrop Gaussian defaults to Mirror

The pinned `backdrop_default_tile_mode_test.dart` uses a 24×16 opaque
red/blue scene and Source restore. Omission and explicit Mirror match
across the sampled row. The first pixel is (130,0,125,255); explicit
Decal gives (123,0,132,139), and Clamp gives (183,0,72,255). The distinct
explicit controls distinguish mirroring from both transparent and
edge-color extension.

The old native shortcut produced alpha 140 at the first pixel instead
of matching explicit Mirror's 255. The optimized Gaussian and a
configured lone Gaussian now both match the complete explicit-Mirror
Vulkan frame byte for byte. Explicit Decal and Clamp remain distinct.
Flutter and Vulkan differ in absolute RGB at some points, so this is
a default-policy comparison, not a cross-renderer golden match.
An exploratory composition could not distinguish the explicit tile
modes at the edge; composed and bounded filter behavior is not changed.

### Bounded diagonal backdrop placement

The bounded arm of the [diagonal backdrop probe](reference-probes/test/diagonal_backdrop_blur_test.dart)
uses an explicit Decal rectangle. With one local sigma at either sign
of 45°, pinned Impeller spreads red to all four diagonal samples. Equal
local sigmas leave those samples clear. The software reference still
shows the one-axis diagonal pattern.

Mounted Vulkan previously left all four samples clear in the one-sigma
case. The bounded backdrop now uses the signed target-axis projection
shared with bounded foreground blur, while the source mask remains in
local coordinates. Both reference modes, the eleven mounted backdrop
checks, and the fourteen shader readback checks passed.
The pinned probe and all nine focused Vulkan backdrop checks passed.
No original registration was added.
