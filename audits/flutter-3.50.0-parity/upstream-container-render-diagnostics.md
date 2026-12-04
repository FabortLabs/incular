# Container render diagnostics

Six original registrations at `widgets/container_test.dart:66,75,140,244,374,529`
passed with the pinned Flutter SDK. Ten focused Incular checks passed across
`flutter350_container_render_diagnostics`, `flutter350_element_diagnostics`,
and `flutter350_container_shape_clip`.

The control uses a Container with a background, foreground, explicit size
and additional constraints, margins, padding, and bottom-right alignment.
It checks the one-line Container description and the diagnostic tree of its
mounted children. Diagnostic severity controls exposure of measured constraints,
size, offset, dirty flags, optional baseline, and render identifier. The outer
box measures 63 × 88 with the aligned child at (26, 43); changing the width
to 54 recomputes the outer width to 64 and the child x offset to 27.

The debug, fine and hidden level comparisons remain partial: Incular
exposes retained layout information, but does not reproduce Flutter’s
RenderBox text or private wrapper hierarchy. The painter error case is partial as well. Incular reports
the actual number of unclosed saves separately from a restore without a save
and tests that subsequent recordings work, but it does not attach Flutter's
BoxPainter diagnostics subtree.

## Info-level colors and geometry

The unchanged original at line 75 passed. The mounted native counterpart
checks the actual retained Info-level snapshot at 3× device scale: the
background and foreground are each 53 × 78 and the child is 25 × 33. The
three reported ARGB colors equal the painted colors, including the
foreground's alpha of 127. Flattening the actual paint transforms verifies
the backgrounds at (5, 5) and (26, 43), followed by the foreground at
(5, 5). All 15 focused native diagnostic and animated-Container tests
passed. This is a paired mismatch: Flutter additionally prints the Dart
wrapper hierarchy and asset ImageConfiguration, which the native
snapshot does not expose.

## Focus when a shadow moves from foreground to background

The pinned authored `container_decoration_focus_retention_test.dart`
focuses a real editable child by tap, selects offsets 1–3 in
`draft`, and moves one shadowed decoration across the text three
times. Explicit 4 px padding keeps the child layout unchanged.
Flutter retains the editor element and render object, the selected
range, and the open keyboard connection. Backspace still edits the
selection to `dft`.

Before the fix Incular replaced the keyed editor on the first move:
the full background painter wrapped the child in a different subtree.
The background now shares the foreground's retained decoratable box
and keeps the painter in its own slot. The test verifies the same
editor and geometry, a single fill on the correct side of the glyph
run, the same text-input client without reconnecting, and a real
Backspace. Forty-seven focused native checks and five required
WGPU Vulkan readbacks passed, including pinned shadow and clip
pixel fixtures. This authored case adds no upstream registration credit.

### Directional radius without a child clip

The same input comparison now includes a 16 × 8 top-start ellipse
under RTL. Flutter kept the editor mounted, but Incular's background
used a direction-resolving builder above the content and replaced
the editor. For a decoration without child clipping or logical border
padding, the retained paint object and its painter now resolve the
radius in scope. Missing direction still reports the Container as
the owner. The real editor retained its render ID, selection, client,
and Backspace behavior through all three moves. The mounted fill
contour includes (1, 1) and excludes (199, 1), matching the pinned
RTL shape.

A separate actual Vulkan WGPU test follows twenty exact RGBA samples
through five frames, switching LTR/RTL and circular/elliptical paint.
The same Container and render object paint the clear corner on the
correct side throughout. Both pinned probes, 47 focused native tests,
and three WGPU fixtures passed. This does not claim coverage for
switching the direction requirement of an explicitly clipped child or
for changes to directional border padding.

### A logical border that changes content padding

The authored start-border test moves a 4 px red stroke from foreground
to background, changes the ambient direction while it is behind the
text, then moves it forward and back. The same editor is retained
in both implementations. The background consumes exactly 4 px of
width (192→188); it moves the content 4 px right in LTR but not in
RTL. The foreground consumes no space. The native painter emits one
red side on the correct physical edge and on the correct side of
the glyph draw. Its text-input client stays connected and its
selected range still responds to Backspace.

Before the fix Container's background direction resolver replaced
the editor. The background now leaves standard logical insets for
the retained Padding to resolve, while its painter uses the same
direction. The three pinned probes and 35 focused native checks passed.
Explicit child clips and custom border types retain their earlier
resolution path. This adds no upstream registration credit.

### A retained explicit clip that gains a logical corner

With explicit hard clipping enabled, the authored Flutter case
switches a focused Container from a square to a 16 × 8 top-start
ellipse, follows it across LTR and RTL, and removes then restores the
corner. Flutter keeps the editor and both its text selection and
keyboard connection. The previous native direction builder replaced
the editor when the corner first became logical.

Incular now resolves the BoxDecoration's corner in the existing
ClipPath's scope. The live editor keeps its element, render object,
input client, and real Backspace behavior. Both native path edges
match the reference containment samples. Required Vulkan WGPU
readback also verifies 20 RGBA samples through five clip changes
without replacing the actual painted child; geometry outside the
requested corner does not change. The pinned authored case, 30
focused native checks, and four WGPU checks passed. Independently
supplied custom clip delegates use their existing reclip behavior.
This adds no upstream registration credit.

### Switching between BoxDecoration and ShapeDecoration

The pinned authored test swaps a rectangular box's background to a
stadium ShapeDecoration, back to the box, and again to the shape
across direction changes. The previous Incular shape layout and painter
both introduced different parents for the editor. Flutter retains it
and does not clip it unless requested.

The native painter now uses the same retained slot as BoxDecoration,
and no-clip shape insets are resolved by the existing Padding.
The focused editor's identity, measured rectangle, selection and
keyboard connection stay intact; Backspace still changes `draft` to
`dft`. A real WGPU capture checks the same white child at (1, 1)
outside the stadium, while (7, 1) switches from blue to clear and the
center stays blue. No clip was added. The pinned authored case and
46 focused native checks and nine required WGPU checks passed. This
does not yet compare switching
between decoration families while the child is explicitly clipped.

### The same retained slots through a driven transition

The authored DecoratedBoxTransition probes drive a mixed box-to-stadium
decoration through 0, .25, 1, .25, and 0 in both paint positions.
Neither endpoint or an intermediate value remounts the focused editor.
The native comparison checks the actual fill is drawn exactly once, on
the configured side of the glyph run, while the same editor, selected
range, render identity and text-input client survive. Backspace still
changes `draft` to `dft`. Both pinned cases and 20 focused native tests
passed; no separate transition-specific production change was needed.

### Switching between explicit box and shape clips

The same mounted editor is now compared with hard clipping enabled
throughout. The pinned box clip includes (1, 1), the stadium excludes
it, and both contain the center. Incular previously replaced the
editor on the first change to the stadium. Both clip delegates now
resolve in the same ClipPath and keep the child retained, including
its focus, layout, selection, and text-input client on all moves.

With requested clipping, a real WGPU capture sees the white corner
child under the box and sees transparent instead under the stadium.
Moving back restores the same child. Without clipping, the white
corner remains visible. Both pinned cases, 29 focused native tests,
and six required WGPU tests passed. This authored coverage does not
add an original registration.

### Logo decoration focus and transparent hit bounds

Three pinned authored cases cover both clip modes when a live Container
changes between box and logo decorations, plus real taps on the logo's
transparent margin. In both implementations the editor retains its
element, render object, selection, and input connection through the
switches, and Backspace still changes `draft` to `dft`. Taps at
(1, 1) and (99, 99) reach the decoration of a 100 × 100 box; the
point at (100, 50) remains outside.

The previous stack wrapper remounted the editor and lost the tap at
(1, 1). The logo now uses the ordinary retained decoration painter
slot and rectangular hit bounds, with no special animation wrapper.
It uses the same ClipPath descriptor as other families and still
lowers its rectangular clip without a path mask. All 34 focused
native tests and four required WGPU tests passed. No original case
was added to the upstream count.

### Custom border insets do not replace the editor

A custom border with a direction-dependent inset reserves exactly 4 px
of the background content width and none in the foreground. The pinned
and native fixtures move the border behind the focused editor, change
RTL to LTR, then move it forward and back. The width goes from 192 to
188 px, and only the LTR background shifts the editor 4 px right.
The stroke is painted once, on the same physical side, with the same
selection, render identity, and text-input client throughout.

Previously the custom border required a Container-level builder,
which replaced the focused child. Padding now calls the custom
inset calculation in its mounted scope. Lazy extent estimation does
not call it with a guessed direction. The unchanged authored Flutter
case, 42 focused native checks and four required WGPU regressions
passed. No original case was added to the upstream count.
