# Debug opacity bypass preserves translated placement

The pinned Flutter `widgets/opacity_test.dart:189` PNG golden passed.
Incular's debug-only scene toggle bypasses fractional opacity while
leaving the child's placement, clips, and zero-opacity visibility
unchanged. An unchanged setting requests no additional frame.
Nested effect sources are rekeyed for the effective blend so a
blur or other effect cannot replay pixels from the old setting.

Native mounts the same 100 × 100 red box in an opacity group at
(140, 40), one repaint boundary above it. The box keeps the same
recorded placement before, during, and after the override. An actual
wgpu layer-image readback checks interior pixels and each exterior
edge. RGB stays red, opacity changes 128 → 255 → 128, and the
surrounding pixels stay transparent. Three adjacent wgpu capture
checks and the focused runtime and compositor checks passed.
This verifies scene behavior; it is not a port of the Flutter
VM service-extension protocol.
