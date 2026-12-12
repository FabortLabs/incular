# Path Boolean fill rules and normalized outlines

Two authored checks passed on pinned Flutter 3.50.0. These are not
additional upstream registration sites.

- Both operands may share exactly the same commands but fill different
  regions. The nested rectangles in the nonzero operand fill the center;
  identical commands interpreted even-odd do not. All five operations
  now produce the expected shell and center. Filling changes neither
  the retained geometry ID nor other clones. Transforming a path keeps
  its fill rule. APIs that take an explicit fill rule still honor that
  explicit rule.
- A disjoint cutter should not preserve the subject's interior edges.
  Two overlapping subject rectangles now produce one contour; a
  stroke-only WGPU readback sees the real exterior edge and no pixels
  along either formerly internal edge. A disjoint single rectangle
  still retains its existing geometry ID.

The old native code failed both controls: it removed the whole filled
area in the mixed-rule difference and kept both contours in the
disjoint case. All eight focused rendering cases, two actual headless
WGPU readbacks, and six adjacent notch behavior tests passed.
