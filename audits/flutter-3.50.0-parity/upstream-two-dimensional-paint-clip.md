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
passed on all six target platforms. The native getters expose the actual
hard-edge clip, 250 px cache, vertical main axis, right and down
directions, delegate and independent controllers before building any
cells. The successful 800×600 layout applies startup offsets 20 and 10
and paints its first cell at (-20, -10). Resizing publishes the new
dimension; a subsequent rejected layout with a controller owned by a
different viewport leaves the last accepted dimension intact. Retained
mounted checks also verify dry sizing, actual offset and repaint isolation.

This is a paired mismatch. Before layout, Flutter's special detached
offsets already report 20 and 10, and reading the viewport dimension
asserts. The native controllers expose those as unapplied startup values
while their live offset is zero, and the dimension is `None` until a
layout commits. All eleven targeted native checks passed.

Targeted paint, hit, reveal, keep-alive, child-geometry and Runtime
hover tests passed with one offline Cargo job and serial tests.
