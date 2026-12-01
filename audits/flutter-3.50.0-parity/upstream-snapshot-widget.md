# Snapshot controller and rasterization audit

Pinned Flutter 3.50.0 passed these originals in
`packages/flutter/test/widgets/snapshot_widget_test.dart`:

| Ref | Observed requirement | Incular status |
| --- | --- | --- |
| :25 | Capture the yellow child, keep it after a red update, then recapture red after clear. | Open: the current widget is a repaint boundary, not a frozen image. |
| :64 | A DPR change does not repaint the disabled snapshot painter. | Open: the snapshot painter path is not implemented. |
| :103 | With a cached image, a DPR change replaces it at the new physical size and disposes the previous image. | Open. |
| :144 | Paint the snapshot as one picture-layer image, even with a repaint boundary inside the child. | Open. |
| :200 | A zero-size child does not error or attempt to allocate a raster. | Open for the enabled snapshot path. |

No case above is counted as paired. A separate Flutter probe verified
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
