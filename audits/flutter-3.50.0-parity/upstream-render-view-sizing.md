# Render-view size selection

The four pinned Flutter 3.50.0 `widgets/view_test.dart` registrations
at :444, :462, :479 and :500 passed. The native fixture feeds the same
physical constraints and 3× device scale into `ViewConfiguration`,
then lays out and paints a real retained child.

The child receives the exact logical constraints in each case.
The configured host frame uses 100×200 directly for the tight view
without reading child geometry to choose the view size. Unconstrained
and bounded views use the child's measured 300×600 and 30×60 sizes.
An oversized 3000×6000 child clamps to 100×200. Each case checks both
the physical presentation size and the actual retained child bounds.
All 13 focused native view, layout, and paint tests passed.
