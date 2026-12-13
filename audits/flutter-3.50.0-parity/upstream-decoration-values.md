# Border and box-decoration values

Eight pinned originals and 30 focused native tests passed. These tests
cover value operations, not cross-renderer golden pixels.

BorderSide shows its bare type name when every property is default.
Non-default color, width, alignment and style remain visible. Border
descriptions collapse four equal sides and omit absent sides in a
nonuniform border. The original border interpolation controls also
pass: absent borders scale the present side, and a transition through
an invisible side changes opacity without substituting an opaque line.

The generic decoration interpolation preserves colors and returns the
same borrowed input when it is identical. A rectangular BoxDecoration
switches to the circular kind exactly at the midpoint. A missing
gradient scales the stored alpha values without destroying the
transparent endpoint's RGB; the native assertions match the original
gradient at negative, fractional, and extrapolated values using the
renderer-neutral RGBA8 representation.

## Shadow values

Six pinned originals and nine focused native tests passed. Optional
shadow and list interpolation preserve an identical source object,
return no value for two absent endpoints, and scale unmatched ends.
The controls verify exact blur radii, style arbitration, one-line
diagnostics, and hash changes. The public copy operation replaces each
field independently without changing the other four. Both older partial
controls are now paired. The shadow value cases do not check GPU
blur-style golden pixels.

## Box decoration equality and hashes

Pinned `painting/decoration_test.dart:161` passed. Separate white box
decorations with equal default shadows are equal with matching hashes.
Native controls show that removed shadows remain unequal and that
the hashes compose normalized gradients and erased image providers,
including signed zero, inferred versus identical explicit stops, and
different error callbacks excluded from paint equality. Shape
decorations share the same image and brush hashing. Fifteen focused
native decoration and gradient tests passed.

## Color and gradient use one paint source

The pinned `box_decoration_color_and_gradient_test.dart` probe compares
direct BoxPainter output with mounted foreground and background
Containers. An opaque green shader stays green when the paint color
is opaque red. A half-alpha red makes the same shader green with alpha
128, not red. An explicitly transparent color clears the painted fill;
an omitted color keeps the gradient fully opaque.

The previous native background path ignored the color's alpha and the
foreground path replaced the shader with the color. The shared painter
now keeps the shader and applies the color alpha to its rendered
source, rather than quantizing each stop first. The usual opaque draw
retains its simple path. The eight mounted Vulkan wgpu captures match
every pixel at 16 × 16, compared with the pinned uniform source.
This comparison uses ordinary source-over with a uniform two-stop
ramp, not every blend mode or gradient edge. The authored probes
add no upstream registration credit.

The editor comparison fixes the child padding at 4 px while switching
between foreground and background and changing the alpha. Without
explicit padding in the first reference run, Flutter replaced the
locally keyed editor: a background BoxDecoration contributes a
zero-inset Padding widget, but a foreground decoration alone does
not. The explicit-padding control isolates the change in paint order
and opacity from that wrapper change.
With fixed padding, both engines keep the same editor, selected range
and input connection through the paint changes. Backspace still
changes `draft` to `dft`. Five pinned probes, four WGPU tests and
four focused runtime tests passed.
