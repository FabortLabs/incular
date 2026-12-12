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

## Perspective scroll under a real touch

The pinned :148 original and native Runtime now keep the center of
the same retained Tile 5 under a physical touch dragged 50 px. The
native test uses the original 0.001 perspective and 45° rotation,
zero cache extent, and 100 px rows in a 200 px-wide list. The
measured paint matrix reports 50 px of screen-space motion within
0.00001 px, while the local controller moves more than 100 px.
The scene contains a real projected picture instead of an affine
fallback.

A required WGPU capture separately toggles a mounted Transform from
perspective to affine and back. Pixels inside the projected shape
remain solid, and pixels covered only by the affine rectangle turn
clear again after re-enabling perspective. Tests also verify the
actual projective point round-trip, finite bounds, and typed error
for requesting an affine matrix when that would discard perspective.

The pinned original and 21 final focused native checks passed.
Additional scroll lifecycle and wheel controls passed. The scope
here is default projective painting and primary touch; this does
not establish nested 3D composition, projective effect sampling,
or native accessibility and trackpad projection.

### Recognizer coordinate mapping

The native gesture recognizer accepts a full invertible planar map.
A control advances a touch 17, then 19 physical pixels through a
nonlinear projection: it stays pending at 17, then starts at 19.
Down behavior maps the first update back to the same physical
endpoint, and the next update is the difference of two mapped
positions, not a scaled vector. An invalid replacement does not
erase the live map. All 15 focused gesture tests passed. This
prepares the native scene comparison above; it does not add a second paired case.

### Mouse annotations under perspective

The paired authored Flutter and Runtime probes use a 100 px MouseRegion
with a homogeneous y coefficient of 0.01. The pointer enters at (20, 20)
in view coordinates and must report (25, 25) locally. Before the fix,
Incular delivered the original view position. It now retains the same
inverse as other raw pointer listeners: the second hover reports the
difference of two projected endpoints, and exit at (80, 60) reports
(200, 150) using the previous hit rather than the new hit outside the
region. Cursor selection and global delta are unchanged. The pinned
probe and all 33 focused native tests passed. This supplements the
mounted perspective touch comparison without adding an original
upstream registration.

### Raw trackpad listener coordinates

A DPR 2.5 physical packet starts over a mounted projective Listener
and sends its update and end outside the projected box. Pinned Flutter
keeps the start hit path and inverse matrix. Before the fix, Incular
kept the path but returned the start's view position (20, 20) instead
of local (25, 25). The mounted packet test now verifies transformed
start/update/end positions, projected pan, and the difference between
the two pan endpoints reconstructed from the separately measured
delta. Global position, measured delta, scale and rotation remain
unchanged. This covers raw Listener delivery, not perspective inside
scale and drag recognizers. It is a supplemental authored comparison,
not another original registration.

The pinned probe and all 17 focused native pointer and trackpad tests passed.
