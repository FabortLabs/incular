# ImageFiltered Gaussian paint lifecycle

The pinned Flutter originals for layer reuse, enabled/disabled, a
zero-area filter, and avoiding repaint of a child during animation
passed. Native retained tests verified one layer ID across sigma 5 to
10, no flattened blur when disabled and one when enabled, child element
and render IDs that survive both toggles, and a zero-size filter that
lays out and paints without error. A separate custom painter is called
once across sigma 5 to 6 while the scene carries the new value.

The enable-state fix retains the Gaussian widget when detaching its
effect. Mixed matrix/color compositions are not credited with the same
retention, and these cases do not claim parity for the pixel goldens.
The adjacent RawImage builder assertion distinguishes an omitted fit
(serving contextual scaleDown or fill) from an explicit override.

## A disabled matrix still owns the same editor

The [pinned probe](reference-probes/test/matrix_filter_editor_focus_test.dart)
toggles a 24 px matrix translation on the same mounted editor.
Flutter retains its layout, focus, selected offsets 1–3, and
keyboard client. Backspace still changes `draft` to `dft`.
The native baseline replaced the editor element as soon as the matrix
was disabled. A disabled matrix now retains an identity pass-through
without issuing an isolated matrix filter, and the existing editor
and client survive. A separate pinned capture checks all pixels of a
60 × 40 frame through the toggle, with a 12 × 10 red rectangle at
x=24 when enabled and x=0 when disabled. These authored controls do
not add an upstream registration. Chains containing a color filter
are not covered here.

Both pinned cases and 49 focused native checks passed. The two
required Vulkan wgpu checks passed, including byte-for-byte
coverage across all four frames of the integral translation toggle.

### Color and composed filters keep their stages when disabled

The same editor and exact-pixel fixtures now cover a pure color
filter and a color filter followed by the 24 px matrix. Previously,
disabling either removed the wrapper path and remounted the editor.
The color stage now detaches its effect but retains the same child
and render identity. All three variants retain focus, selection and
input, while their disabled frames have no color or matrix effect.
The native checks inspect both filter commands and actual Vulkan
wgpu output: the complete 60 × 40 frames contain the expected red
tinted or blue source rectangle at x=0 or x=24, and no residual ink.
Six Flutter scenarios, 50 focused native checks and two required
Vulkan checks passed. This does not compare changing the effect
family or number of stages while already mounted.

### Changing the filter family or composition

The pinned focused editor also switches from a matrix to color, then
to a two-stage color/matrix filter, a disabled color filter, and back
to a matrix. These changes previously replaced the native editor even
though it was still focused. A retained ImageFiltered owner now places
its child directly underneath it. Its compositing stages are updated
or replaced independently, so a different effect type or number of
stages cannot replace that child. The matching tests exercise focus,
selection, the active keyboard client and Backspace in the mounted
editor. The wgpu fixture also changes families in one mounted scene;
the pixels show the requested tint and translation with no stale
effect. This authored check does not add an upstream registration.

Seven pinned cases, 34 focused native checks and eight required
Vulkan wgpu checks passed. The wgpu checks include bounded and
tiled blurs, clipped source sampling, and scaled and rotated morphology.

### Uniform Gaussian constructors share the retained effect

Flutter's pinned fixture switches among uniform Gaussian sigmas 5, 10,
7 and 12 on the same filter layer. The Incular test alternates the
explicit `ImageFilter::blur` and `ImageFiltered::blur` constructors at
those same checkpoints. It previously replaced the layer at sigma 7,
even though the widget and mounted editor were already retained. Both
static constructors now use the same retained stage and unchanged
Gaussian settings. The live blur controller keeps its compositor-only
path. A separate real editor switches from the blur shortcut to an
explicit matrix, disabled blur and enabled blur; focus and selection
remain live, and Backspace still changes `draft` to `dft`.

All eleven pinned probes and fourteen focused native widget and runtime
checks passed. Required headless Vulkan wgpu also matched every RGBA byte
after switching constructors at the same sigma inside a color filter.
The blue halo still reads (0,0,72,255) at (66,48), outside the original
source rectangle. The authored controls add no upstream registration.

### Painted movement does not move the tap target

A 24 px filter translation moves the raster without moving the
20 × 15 logical target. Across enabled, disabled and enabled frames,
a tap at (5, 5) activates it and a tap at (29, 5) does not. Its
published semantic ID and bounds stay unchanged. The [pinned probe](reference-probes/test/matrix_filter_semantic_geometry_test.dart)
and native mounted test both observe actual tap callbacks. A native
control for the general blur changes sigma from 5 to 10 on the same
layer; disabling then removes the layer while retaining the render
object. Nine focused native checks passed.

### A singular matrix suppresses paint, not focus

The zero-scale matrix produces a fully transparent image while active
and restores the original pixels when disabled. It does not make the
editable child inert: the first tap still focuses it, and repeated
toggles retain its client and selection. The pinned capture checks
every 60 × 40 pixel, and the required Vulkan wgpu capture matches.
Nine pinned cases, six focused native checks and two wgpu tests
passed. These are authored controls, not additional registration
credit.

## Foreground Gaussian placement and enclosing bounds

In the pinned `placed_image_filter_blur_test.dart`, an outer 2× X scale
over a width-4 source and local sigma 4 produces the same 64-pixel alpha
profile as a width-8 source with explicit sigma 8. A unit-scale sigma-4
control is narrower. An exact quarter turn over a square maps a local X
Gaussian onto the vertical output axis. The old Vulkan scale case
peaked at alpha 165 instead of the explicit native control's 97, and
its tails stopped earlier.

Foreground and backdrop now share the axis-aligned Gaussian placement
calculation. The retained blur command and visual subtree bounds use
the same mapped sigmas, keeping the scaled halo even inside a parent
color filter. Flutter and Vulkan independently matched the complete
profiles of their scaled, wrapped, and quarter-turn controls. Arbitrary
foreground placement and bounded blur are outside this comparison; no
original registration was added.
The pinned probe and three focused Vulkan filter checks passed.

### Diagonal foreground Gaussian placement

The pinned foreground diagonal probe uses a 45-degree transform. It
checks a one-axis halo, clear perpendicular controls, a second active
axis, and preserving the halo inside an enclosing color filter. Vulkan
previously left both requested diagonal samples clear. It now consumes
the local blur placement, accounts for its projected paint support and
uses directional sampling. The pinned probe and all three focused Vulkan
foreground checks passed; this is not a cross-renderer golden. This
comparison covers unbounded Decal blur and adds no original registration.

### Bounded foreground Gaussian under scale and quarter turns

The [placement probe](reference-probes/test/placed_image_filter_blur_test.dart)
adds an explicit Decal sampling rectangle to the 2× scale and quarter-turn
controls. Pinned Flutter Impeller and mounted Incular Vulkan both spread the
scaled halo to the checked interior sample, preserve it inside an enclosing
color filter, and match their own vertical control after a quarter turn.
Impeller interpolates the scaled halo's outer edge, so the scaled comparison
uses the interior halo rather than a byte-for-byte profile. This adds no
upstream registration.

Incular now maps the bounded kernel's sigmas into target space while
keeping the sampling rectangle in the filter's local space. Enclosing
effect bounds use the mapped sigmas so they can retain the larger halo.

### Bounded foreground Gaussian under diagonal placement

The [bounded diagonal probe](reference-probes/test/bounded_diagonal_blur_test.dart)
uses a 4 × 4 sampling rectangle and explicit Decal. One local sigma at
either sign of 45° fills all four diagonal samples in Flutter Impeller.
Equal local sigmas cancel one of the projected components and leave
the four samples clear. Flutter's software path leaves the perpendicular
samples clear in the one-sigma case.

Incular previously left all four samples clear with one local sigma.
The compositor now projects the signed sigma vector before taking
absolute values for the target axes, as Impeller's `CalculateBlurInfo`
does. The sampling mask still uses the local rectangle, and an enclosing
color filter preserves the measured halo. These are authored probes
with no additional upstream registration.
