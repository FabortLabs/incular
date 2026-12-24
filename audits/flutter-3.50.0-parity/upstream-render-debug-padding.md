# Opt-in debug padding paint

Flutter `rendering/debug_test.dart:56` passed on the pinned Linux tester
and is paired with the native canvas command tests. Missing or empty
inner geometry produces exactly one translucent gray rectangle.
Nonempty geometry produces two even-odd paths: a blue padding fill and
an opaque two-logical-pixel inner outline clipped to the outer bounds.

The native test examines actual contours, paints and covered points,
including the unpainted child interior, the area outside the outer box,
a one-pixel gap that truncates the outline, and a wider gap that retains
fill without spreading the outline. The helper is debug-only and
does not change normal widget painting.

The same exact-name reference run also passed the four render-object
cases at :85, :123, :159 and :181. They additionally require a box or
sliver to drive the debug overlay from real layout. The canvas helper
alone does not close those registrations.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/debug_test.dart \
  'debugPaintPadding' \
  'debugPaintPadding from render objects' \
  'debugPaintPadding from render objects' \
  'debugPaintPadding from render objects with inverted direction vertical' \
  'debugPaintPadding from render objects with inverted direction horizontal'
cargo test --locked --offline -j1 -p incular-rendering \
  --test flutter350_debug_padding -- --test-threads=1
```

## Mounted boxes and slivers before the reversed-sliver follow-up

`Padding` can now omit its child without a dummy render object. The same
mounted box reserves 30×25 for asymmetric insets alone, becomes 60×47
with a 30×22 child at (10, 12), and returns to the original size when
the child is removed. The pinned Flutter probe and the native runtime
test both verify that sequence without replacing the outer element.

The opt-in native debug switch paints a half-pixel-inset one-pixel cyan
outline, then the gray empty or blue occupied padding overlay. It
does not run layout on toggle, and the normal scene has no diagnostic
border at all. An enabled occupied box preserves a hole over the child;
turning it off retains the ordinary child paint. All sixteen focused
native tests across the padding, pipeline and sliver-builder targets passed.

- **:85 and :123, partial.** The original box paint behavior is covered.
  The virtual sliver-side gray fill and blurred axis/padding guides
  still need a native overlay derived from the sliver's own geometry.
- **:159 and :181, reference passed and native comparison open.** The
  original invokes sliver debug paint with vertical-up and horizontal-left
  layout. The padding-box overlay is not a substitute for those paths.

The probe is additional evidence, not another original registration.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe padding_empty_box_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_debug_padding_boxes --test flutter350_rendering_pipeline \
  --test flutter350_sliver_layoutbuilder_parity -- --test-threads=1
```


## Reversed sliver physical padding

The pinned :159 and :181 originals passed. An authored Flutter probe
also checks the physical UP and LEFT origins (0, 520) and (724, 0)
in an 800 × 600 viewport. Asymmetric insets put the child at (12, 10)
inside either sliver, rather than swapping the physical edges.

The native viewport originally emitted no sliver ring at all. It now
records laid-out sliver and child paint rectangles and feeds them to
the existing even-odd padding helper. Runtime display-list checks
cover opaque-blue outline and translucent fill, the untouched child
hole, and points outside the sliver. Normal paint contains neither
diagnostic path. Rebuilding at a new child height changes the bounds
without replacing the viewport, and a childless sliver emits only its
gray padding rectangle. The forward-scroll control checks that the
top strip shrinks from 10 to 4 pixels and then disappears while the
side stays visible. Toggling the overlay does not request a layout
when the saved geometry is already current.

This pairs the two reversed-padding registrations for ordinary
viewport slivers. The blurred green axis guides used in :85/:123
remain separate; those registrations are still partial. Centered
and nested virtual wrapper placement is not claimed by these tests.

Both originals, the two authored Flutter controls, and 24 focused native tests passed.

## Size diagnostics inside an ordinary padded viewport

Both exact same-name originals :85 and :123 passed again. The native
case constructs the :123 topology: ordinary outer Padding, a raw
Viewport, and an empty SliverPadding inside it. Previously, enabling
the size switch painted cyan bounds and the sliver's gray rectangle,
but skipped the outer box's blue fill and inset outline. Both debug
size and the dedicated padding switch now enable those shapes.

The mounted frame checks the two separate blue paths, the untouched
viewport interior and the exact gray (10,10)–(790,30) bounds. Turning
the switch off removes all diagnostic ink without scheduling layout.
All nine focused native padding and pipeline tests passed.

A separate direct Flutter canvas recording shows that the empty sliver
actually paints four blurred green guides before its gray rectangle.
The original :123 negatives only reject the longer sequence with the
blue sliver ring; they do not reject those four guides independently.
Incular's gray and outer-box behavior now pairs as a recorded difference
for :123 because native still omits the blurred guides. :85, the occupied
sliver case, remains separately partial. No renderer was changed.

## Occupied forward sliver and its separate empty box

The exact :85 original records the outer sliver's four green
mask-filtered guides followed by its two blue padding paths. Its
wrapped, childless Padding box independently records a cyan bounds
outline and a gray rectangle. Both :85 and :123 ran unchanged.

The native :85 fixture mounts the same topology. Before diagnostics
there is no border; with size diagnostics enabled it records the gray
box at (10,10)–(790,30) and exactly two even-odd paths for the outer
sliver. Both blue paths leave the box interior and the exterior
untouched. Only the fill reaches farther than two pixels from the
inner edge. Enabling and disabling diagnostics does not lay out the
tree. Ten focused native tests passed. This is a paired difference:
the real occupied sliver still lacks Flutter's blurred green guides.

## Blurred guides on every sliver

The guides that kept :85 and :123 open are now painted. With size
diagnostics on, each visible sliver of a viewport records a circle, the
line along its leading edge and two arrows in 0xFF33CC33. The stroke is
`min(4, paintExtent / 30)` wide and the solid blur has the same sigma:
it is an opaque zero-offset shadow behind the sharp strokes, which is
what `BlurStyle.solid` draws. The guides follow a reversed axis and come
before the sliver's gray rectangle or blue ring.

The native :85 fixture records one blurred group of four strokes at
40/30, below the two blue paths, and still only the gray rectangle for
the empty box. The :123 fixture records 20/30 for the empty sliver. All
four strokes are missing again once diagnostics are off. Both rows are
paired matches. The blur has not been compared with Flutter pixel by
pixel.
