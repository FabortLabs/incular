# Touch scrolling through transforms

## Physical motion, local scrolling

Pinned `widgets/transformed_scrollable_test.dart` passed all four
originals. The mounted runtime comparison dispatches real touch down,
move, and release events, reproducing the physical slop waypoints from
`WidgetTester.drag`.

* :14, at 2× scale, the successive offsets are 50, 85, 85, and 42.5.
* :60, at 0.5× scale, the offsets are 200, 340, 340, and 0.
* :106, after a quarter turn, a physical horizontal drag moves the
  vertical list to 100, a purely vertical drag leaves it there, and
  the last diagonal drag moves it to 30.

Before the fix, both first vertical drags moved 100 local pixels,
and the quarter-turn list ignored the horizontal drag. The viewport
recognizer now uses its hit-test coordinate transform for local drag
details and retains a physical threshold for accepting touch input.
An additional Flutter/native control with `transformHitTests: false`
continues to scroll 100 local pixels for a 100-pixel gesture. The
15 focused native touch, fling, append, and transform tests passed.

## Perspective remains open

The exact :148 reference keeps Tile 5 under the finger: its projected
position changes by 50 screen pixels while the controller travels
more than 100 local pixels. The native fixture exercises the same
matrix and confirms the public constructor rejects its nonconstant
homogeneous denominator. An affine approximation would not verify
the original. A complete implementation needs projective paint and
hit-test geometry in the wgpu path and endpoint-based local deltas.

### Recognizer coordinate mapping

The native gesture recognizer accepts a full invertible planar map.
A control advances a touch 17, then 19 physical pixels through a
nonlinear projection: it stays pending at 17, then starts at 19.
Down behavior maps the first update back to the same physical
endpoint, and the next update is the difference of two mapped
positions, not a scaled vector. An invalid replacement does not
erase the live map. All 15 focused gesture tests passed. This
prepares the native scene comparison but does not pair :148 by itself.
