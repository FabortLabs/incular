# Provider opacity at the raster surface

The unchanged Flutter widget golden at `widgets/image_test.dart:2657`
passed. An additional pinned reference probe makes its result explicit
without relying on a visual impression: on an 800 × 600 transparent
boundary, four uniform 100 × 100 blue images at 0.25, 0.50, 0.75 and
1.00 opacity have straight-alpha bytes of 64, 128, 191 and 255.
Every pixel outside those four centered row slots is transparent.

The native counterpart renders the actual memory provider widget,
retained opacity stages, layout, and raster through wgpu. It uses the
same 329-byte `kBlueRectPng` fixture from Flutter's pinned
`packages/flutter/test/image_data.dart`. The pinned probe and native
readback both check all 480,000 pixels, with no positional or channel
tolerance. Software Vulkan was required for the native test so an
unavailable adapter could not pass by skipping.
