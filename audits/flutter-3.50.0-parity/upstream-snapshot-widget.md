# Snapshot controller and rasterization audit

Pinned Flutter 3.50.0 passed these originals in
`packages/flutter/test/widgets/snapshot_widget_test.dart`. The right column
records the starting point; the mounted-widget section below has current status.

| Ref | Observed requirement | Incular status |
| --- | --- | --- |
| :25 | Capture the yellow child, keep it after a red update, then recapture red after clear. | Open: the current widget is a repaint boundary, not a frozen image. |
| :64 | A DPR change does not repaint the disabled snapshot painter. | Open: the snapshot painter path is not implemented. |
| :103 | With a cached image, a DPR change replaces it at the new physical size and disposes the previous image. | Open. |
| :144 | Paint the widget as one picture layer while both enabled and disabled. | Open. |
| :200 | A zero-size child does not error or attempt to allocate a raster. | Open for the enabled snapshot path. |

None of these cases were paired at this point. A separate Flutter probe verified
the controller behavior now implemented natively: default disabled,
explicit initial enablement, no notification for an equal assignment,
one notification after a policy change, and notification from clear
even while disabled. Native cloned handles share policy and listener
state; dropping a listener token removes its registration. Flutter's
debug use-after-disposal reports a StateError, while the Rust notifier
signals the invalid call by panicking.

## Rendering follow-up

A repaint boundary avoids rerecording unchanged pictures, but cannot
preserve previous pixels after a child update. The implementation
needs an explicitly retained WGPU image with its own dimensions,
generation, and release path; neither a CPU readback in the paint path
nor an always-live boundary qualifies. Use Incular's existing retained
layer capture and WGPU offscreen/composite paths where they fit. Confirm
small exact-color results and cache reuse across repeated frames with
native WGPU pixel tests before closing the original raster case.

Check invalidation independently for clear/allow, physical device pixel
ratio, optional autoresize, a zero-size transition, unmount and
controller replacement. Then test the separate snapshot and live
painter hooks and platform view policy: normal reports an error,
permissive continues live, and forced excludes unsupported surfaces
from the captured image. Flutter's active permissive fallback is reset
by a controller notification or detachment, not by repaint alone.

Both focused Rust controller checks and the no-default-features Incular
facade check passed.

### Retained WGPU image primitive

A recorded layer can now be placed in another display list as an image.
The WGPU backend renders it to a texture once at its captured DPR,
reuses the texture regardless of destination position or size, and
releases it when there are no recordings holding the source. The
normal draw path requires no CPU readback. The native GPU test observed
a 21×17 allocation for a 10.25×8.5 logical source at DPR 2, exact
interior color and transparent exterior at two destinations, and only
one live raster resource through repeated draws. Eight focused WGPU
tests passed with the GL backend. This validates the backend primitive,
not yet the mounted widget behavior.

Flutter's painter replacement, normal/forced/permissive platform view
behavior, and painter allocation event originals (:173, :217, :244,
:265, :334) also passed on the pinned Linux target. Their Incular
comparisons are still open.

### Mounted SnapshotWidget

The attached controller now drives the mounted widget's immutable WGPU
image. Live child updates can lay out and reconcile, but do not repaint
the frozen picture or invoke its descendant painters. Clear replaces
the current image; disabling removes it and resumes live painting.
A retained widget moved through a global key releases the image, as
the Flutter render object does on detach.

The five mounted checks use the original colors and cases, not a
mock texture. The 100×100 yellow child's pixels stay yellow through
a red update and turn red on clear; disabling shows the next live
blue child. The scoped device-pixel ratio changes the image size
from 100×100 to 200×200 independently of the target's device scale.
An empty initial size and a later empty transition both produce no
raster or paint. With autoresize disabled, the old pixels stretch
to the new bounds; enabling it captures the changed size and color.

The fractional reference (:288) passed on pinned Flutter. Incular
compares every byte of the corresponding 10×10 WGPU pixel readback.
With 0.6 px outside the snapshot and 0.4 px inside the child, enabling
snapshotting produces exactly the disabled image, including the black
right and bottom edges. The physical 10×10 source allocation retains
an unrounded 9.4×9.4 logical source rectangle.

The non-rasterizable native surface comparisons use a mounted
PlatformViewSurface. Normal mode reports the checked paint error.
Permissive mode paints live and does not retry until a controller
change. Forced mode captures framework content and hides the separate
host surface while retaining the native view's measured layout.

The image path emits one composite picture. The rerun of pinned :144
verifies the same single terminal picture in both modes by walking the
reachable native layer tree, not counting display-list commands as
layers. WGPU draws the original 100 × 100 yellow child in both modes
without paint outside its bounds. The full tree differs: Flutter
exposes three layers in both modes, while the native run sees seven
with freezing enabled and nine with it disabled. The additional nodes
are retained transforms and empty recording slots, not additional
drawn pictures. The row is a paired topology mismatch, not exact layer
parity. DPR recapture and previous-image release are checked below.

All five mounted snapshot checks and four neighboring WGPU text-contrast
checks passed on the finalized code.

### Custom painter lifecycle

The custom painter now has separate live and image callbacks. A live
delegate can omit the child entirely, or ask the tree to paint and
record the real child. Its notification only refreshes the mounted
picture. In image mode the notification can move or otherwise repaint
the same captured image without rerunning the child or changing the
capture identity. Replacing a painter of the same type can skip paint;
changing concrete type safely repaints without comparing unlike types.

The mounted fixtures cover the remaining callback cases:

- :64: changing DPR while disabled leaves the live paint count at one.
- :103: changing DPR with a snapshot replaces 100×100 with 200×200,
  invalidates the previous owned recording, and invokes the image
  callback again. WGPU actually draws the new capture when presented;
  a custom delegate that omits the image does not need to allocate a
  GPU texture. An ordinary repaint notification reuses the recording.
- :173: replacing one concrete painter type with another works even
  for a zero-sized enabled snapshot. Additional nonempty tests check
  listener transfer and that a same-type false comparison skips paint.
- :334: observed construction and disposal report one pair of events
  for the concrete delegate, including when it is disposed through an
  alias and both handles later drop.

A replacement controller with the same allow policy leaves the image
in place and moves invalidation to the new controller. The original
controller's subsequent clear is ignored; the new one recaptures.

Seventeen focused native controller, painter, and neighboring paint
checks passed. Six mounted WGPU pixel checks passed as well, including
an identical live/frozen frame and movement of the same cached image.

### Fractional texture sampling recheck

The unchanged :288 reference passed again. WGPU had regressed on the
same fixture: 17 edge pixels were darker when snapshotting was enabled.
That exact byte pattern was reproduced with the preceding compositor
implementation, before identity placement bypass.

Axis-aligned image composition now aligns the raster quad to the pixel
centers inside the destination and derives its texture coordinates
from the original continuous bounds. This avoids letting rasterizer
subpixel rounding shift linear sampling toward a transparent texel.
Rotated and skewed images still use the existing projective path.
The original 10×10 live and frozen images are byte-identical again.

The authored `snapshot_fractional_two_dpr_test.dart` verifies a 20×20
frame at DPR 2, with the source translated to (2,2) physical pixels.
Every pixel agrees with live paint on pinned Flutter and wgpu. The
native source is still a 17×17 allocation for an 8.2 logical-pixel
extent. All seven SnapshotWidget Vulkan checks passed, alongside the
focused texture and maintained-visibility readbacks. The authored
control adds no upstream registration.
