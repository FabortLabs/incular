# Mounted state, descriptor replacement and inherited updates

Pinned originals: `widgets/did_update_widget_test.dart:9`,
`widgets/init_state_test.dart:31`, and
`widgets/mark_needs_build_test.dart:9`. All three passed unchanged;
all three native mounted counterparts passed.

- Replacing a compatible descriptor changes the retained output from
  “hello” to “world”, with one synchronous setter invocation and no extra
  rebuild in the next frame. Flutter invokes the setter in its separate
  `didUpdateWidget` hook; Incular applies the new input in the same
  mounted builder invocation, before emitting the text.
- On its first invocation, Incular's builder is already mounted and can
  walk the parent, explicit View, and root in nearest-first order.
  Flutter performs this in `initState`, before build, under its implicit
  test view and RootWidget. The native callback phase and host differ.
- An initial build, descriptor replacement, explicit dirty request,
  and inherited direction change each trigger exactly one native build.
  Synchronous self-updates are visible in the same build, with no fifth
  build scheduled. The test distinguishes newly supplied input from
  an inherited change, checks the displayed label, and asserts the
  same per-step counts as Flutter. These are observations inside the
  native builder, not independent subclass lifecycle callbacks.

The outcomes are paired differences for lifecycle shape, not failures
of the visible text, ancestor traversal or rebuild coalescing.
