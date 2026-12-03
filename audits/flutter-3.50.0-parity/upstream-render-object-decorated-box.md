# DecoratedBox render ownership and paint

All five original registrations in
`packages/flutter/test/widgets/render_object_widget_test.dart` passed
on pinned Flutter 3.50.0.

| Registration | Native evidence |
| --- | --- |
| :73 | A childless DecoratedBox has a real decorated render and no child. Updating the decor retains the same render. Native color controls verify actual background paint and no implicit border. |
| :93 | The same parent render survives the six direct, wrapped and empty child configurations. A wrapped nested decoration paints after its parent, and removal retires its stale element identity and paint. Partial: Flutter's stateless wrappers do not introduce a render-object parent; Incular's Builder uses a retained proxy. |
| :170 | The parent stays mounted while its removed descendant render IDs stop resolving in both directions. This is an intentional lifetime difference: Dart references can still inspect the old detached subtree, while Incular exposes generational handles tied to the live tree. |
| :209 | A mounted Builder reads inherited orientation and changes a childless decoration from green at 400×300 to blue at 300×400, without replacing that render or emitting a border. Incular's dependency lives at the Builder rather than a Dart render-widget subclass. |
| :235 | Reference-only. The original custom RenderObject intentionally skips its child during visitor traversal. Incular's compact decorated renderer has a framework-owned child slot and does not expose that overridable visitor. |

`DecoratedBox::empty()` supplies the real optional slot without
requiring an authored filler. A complex painter is laid out separately at
the content box's own size; a childless decoration needs no dummy content.
Explicit foreground paint is exercised at 30×20. These comparisons inspect the
rendered display list and retained identity, not a WGPU bitmap.

All 26 focused Incular render, decoration, container, and hit tests passed.

## Changing position on a mounted decoration

An authored pinned Flutter capture toggles a half-alpha red fill
behind, in front of, and behind an opaque blue child. The captured
pixel becomes blue, blended red/blue, and blue. The same unkeyed
stateful child keeps its tap count throughout.

The native baseline replaced the child's element when the same
simple foreground decoration introduced a multi-stage painter.
Compact decorations now move their existing picture layer before
or after the existing children. The native regression verifies
stable child identity across both toggles, paint command order,
and actual cumulative tap counts. Both engines' authored controls
and all six native decorated-render tests passed. This authored
case does not add an upstream registration.

A follow-up checks the circular fill, which uses the multi-stage
painter in both positions. Its original native toggle also
replaced the unkeyed child's element and render IDs. The private
paint stack now reconciles stable painter and content slots,
without touching an app-authored key. The circle keeps its actual
tap count, and a focused editable child still receives text after
both position updates without refocusing. Flutter's circle and
rectangle capture probes and 35 focused Incular cases passed in that
batch. The private stack still serves other layered-decoration users.

### Changing between a compact fill and a layered painter

A tapped editor in rectangle/background → circle/foreground →
rectangle/background keeps the same Flutter element and primary
focus and accepts both real test-input updates. The Incular baseline
changed both the live focus owner and the editable element when
switching painters, even though the external focus node could still
report focus.

Both painter modes now keep the authored content as the same direct
child. When needed, a private painter is placed at the resolved size
of the box; changing paint order changes the compositor order, not
the element order. The reverse circle → rectangle → circle loop
checks the actual red/blue painted order and three cumulative taps
without remounting unkeyed content. Tests with and without real
content check live size, dry size, and both intrinsic axes under
nonzero minimum constraints. These are authored probes and do not
increase the upstream registration count.

## Replacing a decoration removes its old border

A pinned Flutter capture checks the same mounted render changing from
a blue box with a 4px red border and 8px rounded corners to a plain
green box. Pixels at the edge, corner and center are all green after
the update. The first Incular run submitted a real Border paint command
for the fill-only replacement because the builder retained fields
derived from the previous decoration.

The repaired compact painter derives fill, border and corner radius
only from the current BoxDecoration, while independent direct settings
remain available. Native checks retain the render identity, emit no
border and paint a square green fill. They also remove an omitted old
fill and keep an independently requested border and corner radius.
The capture is an authored comparison, not an additional upstream
registration.

All 29 focused native paint, hit, and lifecycle checks passed.

Five focused Flutter probes and 60 focused Incular decoration, hit,
image, and lifecycle tests passed. Flutter probes read actual pixels;
Incular tests inspect painted commands and the live input client.

## Inspector support for optional children

The inspector's property summary still assumed DecoratedBox had a child
after the widget began supporting an actual absent child. This broke
the native `devtools` feature at compile time. The inspector now publishes
the child only when present. A mounted test toggles absent → Text →
absent and checks all three node-detail replies; all 15 focused DevTools
checks passed. No upstream registration was added.

## Switching to a direction-dependent rounded corner

The authored Flutter probe changes a focused editor's rectangular
decoration from square/background to a 16px top-start corner/foreground
and back. It retains the same mounted editor and accepts both text
updates. The pre-fix native test found a different live focus owner
after the first switch, even though the external focus node still
reported primary focus.

Compact rounded decorations now resolve the corner in the existing
render object, rather than inserting or removing a builder around the
authored child. The direction used for hit testing comes from the same
mounted scope. The childless control checks both top corners through an
LTR → RTL change, the actual rounded paint command, and unchanged
element and render IDs. Direction is still required where the corner
cannot resolve without it. This authored comparison adds no original
registration, and does not cover complex directional painter changes.

All three pinned authored cases and 33 focused native cases passed,
with the native inspector feature enabled.

### Layered elliptical corners and directional borders

The same tap and text-entry sequence now also covers a 16 × 8
top-start ellipse and a three-pixel start border. Flutter retained the
editor in both; the old native layered route replaced its primary
focus owner in both. Incular now resolves these decorations inside the
private painter, not by inserting a builder around the decorated box.
Its authored child remains under the same render object.

The pinned capture and native WGPU Vulkan readback each check six
samples in six successive 60 × 40 frames. Changing LTR to RTL moves
the clear elliptical corner and the green border to the opposite
side. Both plain controls remain blue, as do the samples four pixels
inset from either side. The decoration's live element and render ID
survive every switch. This is an exact 36-sample RGBA comparison, not
an assertion about unsampled antialias edges.

Six pinned authored cases, 59 focused native widget/runtime cases,
and all three selected WGPU cases passed. The two adjacent GPU cases
recheck RawImage filter defaults and released-image snapshot lifetime.
There is no new upstream registration credit.
