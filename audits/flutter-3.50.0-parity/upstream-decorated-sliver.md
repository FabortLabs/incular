# DecoratedSliver paint space and order

Six pinned `widgets/decorated_sliver_test.dart` registrations pair:
four axis/reverse combinations (:186, :228, :271, :314), and the
main- and cross-axis groups (:358, :402). After a 200 px scroll the
native centered border rectangle has exactly the Flutter position
and dimensions: (0.5, −199.5) × (99, 499) vertically forward; the
vertical reversed origin is (0.5, 0.5); horizontal transposes
those coordinates and dimensions. Both groups emit a single outline
around the union, not separate borders around the constituent boxes.

The old retained wrapper applied the decoration to each materialized
child. The new retained paint layer uses the whole sliver paint extent
and cross-axis constraints, while preserving inner layout, keyed child
identity, measurement, and hit testing. A cached layer scrolls into
view without a new layout pass. An authored paired fixture changes
paint order on the mounted instance, keeps the same child, and confirms
the decoration can paint before or after the child without taking its
hit target.

Twenty focused native tests and seven Flutter comparisons passed.
A stale shared native test helper also now handles HardEdgeRect
explicitly, so the existing targeted sliver regression compiles.
These checks compare actual generated paint, not engine-specific
stroke commands or Flutter's golden image pixels. Generic external
BoxPainter lifecycle, infinite scroll, and pinned-header variants
remain outside this batch.

## Pinned header outline

Pinned :502 now pairs. A real 50 px pinned header in a 300 × 100
viewport emits exactly one 299 × 49 centered outline at (0.5, 0.5)
both before scroll and after jumping to 200 px. The border still
paints after the content scrolling beneath it. The full focused
DecoratedSliver native target passed.

Pinned :446 and :558 also passed on Flutter and are recorded as
reference-only. The finite cached layer and basic pinned case do
not certify unbounded lazy lists or the bounced, stretched size
and stroke alignment of the original overscroll gesture.

## Stretching header paint geometry

Pinned :558 is now partial. The original Flutter drag reaches a
225.1 px stretched extent. Injecting that same observed overscroll
into the native viewport exercises the retained resizing header, the
real centered one-pixel BoxDecoration stroke, and the generated
path. Native paints one 300 × 225.1 outline from (0, 0), then one
300 × 200 outline when reset, without extending logical scroll
range. This controls the painter and placement, not whether Incular
derives 25.1 px from the exact same pointer gesture.

## Real stretch gesture

Pinned :558 now pairs, not just at an injected geometry. The authored
Flutter and native retained tests send the same touch down, 20 px
move, 25 px move and up to the scrolling content. Both produce
−1.1666667 after the first move and −25.079237 after the second.
Release does not immediately change the offset. The actual centered
one-pixel border then has its 300 × 225.079237 path at (0, 0).
Seven focused Rust cases passed; the explicit-offset control remains.

A later regression narrowed the outline to the measured 200-pixel
child. The pinned original and
`decorated_fixed_child_stretch_test.dart` show that a fixed-size
persistent header child remains 300 × 200 while its decoration grows
to 300 × 225 at −25 pixels, with no change in maximum scroll offset.
Incular now keeps those extents separate. The injected-offset and
real-drag cases passed again, along with 57 focused neighboring
checks. Required Vulkan/wgpu also read back a separate 120 × 160
scene: the outline moves from a 70-pixel to an 85-pixel extent and
returns to a byte-identical starting frame. This restores the
already-counted :558 match; the new probe adds no registration.

## Retained custom painter lifecycle

Pinned :15, :43 and :81 now pair. The custom paint factory is not
called on descriptor construction, produces one actual painter for
the mounted 800 × 100 sliver, and disposes exactly once on removal.
Changing the factory disposes the previous painter and paints with
one new instance. Moving the same painter from foreground to
background keeps its state and calls paint once more. Native paint
has its canvas already translated to the leading edge; the local
origin is zero. This does not implement Flutter's asynchronous
BoxPainter onChanged callback.

## Infinite maximum paint extent

Pinned :446 and the authored finite-ending control both passed. The
mounted native case uses the public uncounted SliverList, not a renderer
subclass that fabricates infinite geometry. The native baseline sent a
429,490,180,000-pixel border height to the renderer because it treated
the finite seek estimate as a real paint boundary.

While the end is unknown, the decoration now follows the layout cache.
The black one-pixel stroke has exactly the pinned centered rectangles:
(0.5, 0.5) × (299, 349) before the scroll and (0.5, −199.5) × (299, 549)
after a 200-pixel jump. Its painted bottom stays at 349.5. With a
delegate that returns null at index 4, the same jump discovers the
end, reports a maximum scroll offset of 300, and draws the finite
399-pixel border. The scroll metrics retain their infinite public
extent until the end is found. The existing synthetic geometry
control stays covered separately.

All 34 focused native decoration and sliver clipping tests passed.

## Respecting the constrained cross axis

Five pinned SliverConstrainedCrossAxis cases pair: a 50 px cap, a live
update to 80 px, a cap larger than the viewport, a horizontal cap, and
parent-data flex zero. Real child measurement confirms that the cross
cap does not reduce the 100 px main paint or scroll extent. The keyed
child stays mounted through the live updates. The pinned cross-axis
group's two fixed lanes also pair: widths 60 and 120 at x=0 and x=60.
A mixed native control checks that only the remaining width feeds flex.

The Flutter reference probe and the native compositor agree in both
wrapper orders and axes: a capped 120 px child in a 300 px viewport
has one centered border around its actual cross extent. Before this
fix the native child and border could both use the full viewport.
Fifteen focused native tests passed across the three affected targets.

## Original background and foreground pixels

The exact :117 golden test passed on pinned Flutter after locally
generating both images from that unchanged source. The
[fixture provenance](reference-probes/fixtures/decorated-sliver/README.md)
records the commands and image hashes.

Incular mounts the same three rows, 16 px sliver padding and opaque
blue decoration and captures the mounted RepaintBoundary through the
real WGPU backend (headless Vulkan). Both 800 × 600 images match every
RGBA pixel: **0 of 480,000 differences in each image**. Background
paint leaves all three rows visible; foreground paint fully covers
them. Neither mode paints an extra border or pixel after y=331. The
focused `decorated_sliver_original_images` test passed with
`INCULAR_WGPU_REQUIRE_GPU=1`. No production rendering code changed.
