# Deferring the first submitted frame

Both originals in pinned `widgets/binding_deferred_first_frame_test.dart`
passed. Two native fixtures hold the window with one or two independent
async loaders. They run retained build/layout while the host receives no
display list, then release the loaders and submit the real content. The
one-loader comparison verifies the loading state persists across another
frame, completion clears the presentation gate before the next frame,
and the next frame replaces the loading content.

The Rust root build context supplies a cloneable gate for the current
window. The gate counts balanced deferrals, requests a warm-up when
one is released, and stops withholding scenes after the first native
submission. Native accessibility also waits for the first released frame,
rather than publishing the intermediate loading tree. A control verifies
that releasing only one of two loaders wakes the UI without submitting
its scene or blocking another window, and that a later defer/allow
pair no longer affects presentation. This uses a window-local gate in
place of Flutter's application-wide renderer binding.

All 24 focused native first-frame, warm-up, and accessibility activation
tests passed.

## First-frame acknowledgment and root attachment

Three unchanged pinned widget-binding originals passed. With a held
scene, the Flutter rasterized flag is false when the test delivers
timing callbacks; releasing the frame and delivering the next timing
callback changes the flag. In the native offscreen runtime, a held frame
produces no host scene. Releasing it produces real ready content, but
does not count it as presented. An unsuccessful host report still counts
zero; the explicit successful report counts one. The source of the
acknowledgment differs. Incular's host reports presentation separately
from producing a scene; the runtime fixture does not claim a GPU
raster-completion notification or a Dart first-frame future.

The root-attachment original separately shows Flutter scheduling a
frame after attaching the root to an already resumed binding. The
mounted native root starts with first-frame demand at construction and
runs its initial callback only when the host drives a frame. The
sequence is a paired architecture difference.

The Dart developer UserTag reset test is reference-only. Native frame
metrics and host presentation reports do not manipulate a Dart VM user
tag. All 17 selected native deferral, lifecycle and timing checks passed.

## A delayed timing report during a new first-frame hold

The unchanged `widgets/binding_live_test.dart:12` ran successfully with
Flutter's live test binding. An earlier submitted frame's pending timing
callback remains valid when the binding starts a new root and defers its
first frame; the new content still builds without sending a frame.

The native test submits a real scene from one view, opens a second
view with its first-frame gate held, and drives a withheld draw. The
earlier view's delayed renderer record and separately delivered timing
timestamps still reach observers with their original values. Its
renderer contribution is exactly 11 microseconds; the deferred view
has no presentation and its gate stays closed. Releasing that gate
produces the new scene and its separately acknowledged timing record.

Incular's timing boundary is per native view, not one Flutter test
binding whose first-frame state gets reset for another root. This is a
paired architecture difference. All ten focused frame-timing and
deferral tests passed.
