# DragBoundary coordinate spaces

All three exact registrations in pinned
`packages/flutter/test/widgets/drag_boundary_test.dart` passed.
A retained 100×100 boundary at (100,100) clamps a 20×20 dragged
rectangle at (50,50) to (100,100) in view coordinates and leaves
(150,150) unchanged. In the boundary's own coordinates, (50,50)
stays put and (90,90) clamps to (80,80). The same descendant can
query either delegate, and all checks use the real mounted bounds.

With no boundary ancestor, a descendant still accepts rectangles
unchanged, including one 300×300 rectangle well outside its own
100×100 box. Five focused native tests passed.
