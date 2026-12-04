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
