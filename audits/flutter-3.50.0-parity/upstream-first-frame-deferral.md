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
