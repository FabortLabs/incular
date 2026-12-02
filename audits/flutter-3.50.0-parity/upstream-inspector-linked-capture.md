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
