# Image source identity under inherited configuration changes

The four unchanged `widgets/image_test.dart:243,285,336,380` cases
passed. They distinguish a provider whose source key depends on the
local image configuration from a provider whose key does not, both when
keyed MediaQuery scopes exchange positions and when only the globally
keyed Image moves between stationary scopes.

The four native mounted comparisons keep the same image element,
record each real resolution, and inspect the decoded pixel the widget
paints. For a configuration-aware source, the resolution sees DPR 5
then DPR 10 and the image's pixel changes accordingly. With a
configuration-independent key, DPR 5 is seen once and the exact
original image stays mounted after either move.

The provider trait now exposes configuration key equivalence with
the full configuration as the compatibility default. File, memory,
and network sources ignore fields their source keys don't use.
Bundled assets compare the bundle and their density selection where
applicable. Resized providers still consider the derived physical
dimensions, so ambient DPR changes can change raster size even if the
underlying source key remains stable. The targeted real cache-size,
bundle selection and scroll-aware controls remain green.
