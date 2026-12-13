# Linked layers in cropped screenshots

The authored Flutter probe captures a mounted follower whose leader is
outside the requested subtree. With a two-pixel margin, the 76 × 42
screenshot contains the green follower at (2, 32) and the blue local
marker at (62, 2), but no red from the external leader. Capturing the
leader separately shows only its red ink. The whole screenshot shows
green over red at the linked location, and the retained follower's
identity and position do not change across captures.

Incular's Vulkan wgpu readback originally returned a transparent pixel
at (2, 32). The recording used crop-relative coordinates while the
link's published leader transform was still in window coordinates.
The compositor now rebases linked positions through the capture root
and crop origin, without republishing links or changing the regular
scene. Wgpu verifies the exact pixels in the subtree capture, a crop
of the whole scene, and an ancestor scaled 2× horizontally. All eight
focused layer-image tests passed, including opacity, independent caches
and synchronous/asynchronous readbacks.

This is authored pixel evidence for the linked-placement issue behind
`widget_inspector_test.dart:5880`. It does not count that original or
the rotated golden at :6000. It also does not claim Incular implements
Flutter's inspector screenshot service.

## Rotated capture and screenshot registration limits

A separate [Flutter probe](reference-probes/test/rotated_linked_capture_test.dart)
and its wgpu counterpart exercise opposite quarter-turns around the
leader and follower branches. They agree on every pixel in a 54 × 82
local image: green at x=2–9, y=2–7; a blue reference box at x=40–51,
y=68–79; and transparency everywhere else. The external red leader
is present in the whole scene but absent from the crop. Capturing
and reading the crop leaves the whole image byte-identical, and the
native retained placements are unchanged. All nine focused wgpu
capture tests passed with a required Vulkan device.

The three unchanged source fixtures at :5042, :5880 and :6000 were
first run without updating goldens. They reached the first comparison
but could not find the corresponding official PNGs. Regenerating
local PNGs from the exact pinned runner in a disposable checkout let
all three finish, including the non-golden assertions, and a second
run matched those local images. This confirms repeatable reference
output, not a match against the unavailable official baselines.

All three originals remain partial. :5880 and :6000 have the authored
linked-layer checks above, not full scene-by-scene pixel ports.
:5042 shares the independent DPR, transparent margins and retained
parent-scene checks, but the native layer API does not implement the
Inspector's base64 screenshot extension or its complete debug-paint
and dirty-layout behavior.
