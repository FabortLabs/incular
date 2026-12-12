# UIKit and AppKit view creation and teardown

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/platform_view_test.dart`.

| Behavior | UIKit | AppKit |
| --- | --- | --- |
| Create one registered factory instance | :1547 | :2464 |
| Change factory, replacing only the prior instance | :1611 | :2485 |
| Unmount after host creation | :1642 | :2516 |
| Unmount before the host finishes creation | :1660 | :2534 |
| Retain identity across a compatible keyed tree rebuild | :1681 | :2555 |
| Preserve StringCodec creation parameters | :1712 | :2586 |

All twelve originals passed unchanged. The Incular fixture mounts real
UiKitView and AppKitView widgets in a centered 200 × 100 box. Its fake
host consumes actual typed Create, Place and Dispose commands and sends
actual Created notifications back to the runtime. It checks that the
host registry contains exactly the intended factory and view ID,
placement starts only after acknowledgment, a keyed rebuild produces
no new operations, and a replacement uses a fresh ID. A late
acknowledgment cannot wake or restore an unmounted view. The actual
creation bytes decode to Flutter's “creation parameters.”

Flutter's message channel may defer disposal until creation completes;
the typed Incular host accepts cancellation of an outstanding creation
request. The same eventual empty-registry behavior is measured. This
does not verify a physical UIKit or AppKit host or assert identical
transport ordering. Both focused native host tests passed.

## Creation failure reporting

The unchanged :1568 case passes. With a native factory failure, the
Incular regression initially observed the typed error but no framework
report. A widget-owned Darwin creation rejection now reports through
the framework's error handler exactly once, with the original typed
platform failure, its detail `CREATION_ERROR: Failed to create view`, and
the context `while creating a Darwin platform view`. The existing host
observer still receives the same failure and addressed view ID. Repeat
failures and a late success cannot revive the rejected view. All nine
focused native Darwin host and focus tests passed.

The transport remains Incular's typed host protocol; the paired error
assertion compares the reported cause and operation context, not a Dart
exception instance or an actual Apple embedder.

## Accessibility after host creation

The unchanged UIKit :2420 and AppKit :3296 originals passed. The mounted
Incular fixture starts each view at the bottom right of an 800 × 600 frame.
Before the fake host acknowledges Create, no semantic node publishes a
native view ID. The next frame publishes exactly one leaf referencing the
acknowledged ID, with no semantic children. Its local rectangle is
200 × 100 and its transform translates by (600, 500), giving the same
window-space bounds. The native fixture reads the retained semantics tree
and actual element transform. All four focused Darwin host tests passed.
