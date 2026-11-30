# Paint clips and repaint isolation on mounted grids

Flutter's `RenderTwoDimensionalViewport.paint` only paints children
with a nonzero visible extent. With visual overflow and the default
hard-edge policy it clips those children to the viewport. Turning
off the clip still excludes fully invisible cached children.

The native grid previously had no effective viewport clip attachment:
retained cached cells could submit draw commands and partially visible
cells could paint past the edge. The fix installs the actual compositor
clip, bypasses it when disabled, excludes fully cached children from
paint independently of clip policy, and makes the viewport a repaint
boundary. A live test switches hard-edge → none → hard-edge and checks
both the real viewport clip command and which colored cells appear in the
display list. The cached child remains available for a lookup or reveal,
but has no active paint layer.

The pinned original `widgets/two_dimensional_viewport_test.dart:1708`
passed on all six target platforms. It is **partial**: the native
viewport agrees on hard-edge clipping, a default 250 px cache,
vertical main axis, right and down directions, independent startup
offsets, bounded dry sizing, repaint isolation, and the laid-out size.
Unlaid native geometry returns no value instead of exposing the
Dart subclass's `hasSize` assertion. Fixed offsets in that detached
subclass are not the same native API as values applied at attachment.

Targeted paint, hit, reveal, keep-alive, child-geometry and Runtime
hover tests passed with one offline Cargo job and serial tests.
