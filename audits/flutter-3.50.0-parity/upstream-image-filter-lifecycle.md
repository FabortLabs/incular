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
