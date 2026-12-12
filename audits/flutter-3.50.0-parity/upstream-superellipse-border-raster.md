# Rounded superellipse fills, strokes, and clipping

The authored pinned `superellipse_border_raster_test.dart` captures
the seven original `painting/rounded_superellipse_border_test.dart`
scenes. Six are 120 × 300 with a 4-pixel red stroke and a grey fill.
The cases cover zero, circular, elliptical, uniformly clamped,
asymmetrically clamped and partially sharp corners. The seventh
captures an 800 × 600 ClipRect over a 100,000 × 500 decorated box
with a 1-pixel stroke, padding, and asymmetric right corners.

The focused Vulkan/wgpu replay mounts the actual decorated and
overflow widgets and reads the pixels back from the retained
RepaintBoundary. It verifies solid red, solid grey and transparent
neighborhoods throughout the image. For red along the outer physical
clip only, the backend's alpha must additionally agree with 16 × 16
geometric sampling of the outer path within 30 coverage levels
with the same red color. The normal color comparison applies to
interior stroke placement, the clipped long scene and unexpected
drawing in transparent areas. Aggregate alpha disagreement stays
below 0.2% of a fully covered frame for each scene.

All seven real pixel replays passed, including the extreme
aspect-ratio case, without changing the implementation. All seven
original Flutter cases were selected as well, but Gold comparison is
disabled on this host. They remain partial and add no paired count.

## Full-viewport original goldens

The byte-identical originals were replayed with local golden generation.
The images are 2,400 × 1,800 (800 × 600 logical at DPR 3), not the
smaller 1× repaint-boundary captures from the earlier probe. The new
archive preserves all 30,240,000 original RGBA samples. The compact
cases use full-view wgpu readback, including the clear space around the
centered decoration, and compare stable colors plus coverage normalized
to the actual drawn area.

The extreme 100,000 × 500 logical box is a genuine renderer difference.
The pinned Linux Skia dispatcher substitutes a rounded rectangle for a
direct superellipse fill (`display_list/skia/dl_sk_dispatcher.cc:204`).
The Flutter display-list builder approximates a superellipse with its
actual path for stroking (`display_list/dl_builder.cc:1362`). Consequently
that original image has a grey rounded-rectangle sliver outside the red
outline. For example, original pixel (1964, 153) is opaque grey, but the
authored pinned `Path.addRSuperellipse` fill and Incular both leave it
clear. The full-size authored true-path fixture remains independently
checked. The original :299 is a paired renderer difference because the project
retains true superellipse geometry with wgpu instead of copying the
pinned renderer's fallback.

All three focused Vulkan/wgpu test functions passed: the six exact
original compact scenes, the original 1× authored controls, and the
independent full-view 3× true-path wide clip. The pinned Dart path
probe also passed its explicit no-sliver pixel assertion. The six
compact originals are paired matches. A fresh exact :299 replay
regenerated the archived 2,400 × 1,800 PNG byte-for-byte. A direct
three-way native test now asserts the original gray fallback pixel
and independently checks it is transparent both in Flutter's true-path
control and in the WGPU capture. Three opaque stroke/fill and clear
exterior anchors match exactly across all captures. The prior
whole-frame true-path checks still apply.
