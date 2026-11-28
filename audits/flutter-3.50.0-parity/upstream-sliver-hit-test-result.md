# Sliver hit-test axis offsets and the shared path

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `rendering/slivers_test.dart:814,840,916`. All three originals passed.

The public `incular::gestures::SliverHitTestResult` wraps the same live hit path and transform stack as the underlying shared result. A child's logical main- and cross-axis coordinates are adjusted independently of the inverse physical paint translation recorded on its path entries. The delegate is called once and its return value is preserved. The focused tests cover identical path identity, all signed original offsets, the original (7, 11) physical offset, and additional nested, absent, and unwinding branches. The transform is restored for subsequent siblings even when the callback returns false.

Twelve focused Rust tests passed (five sliver, three shared base result, four box transform). This is the public sliver hit-test protocol; it does not swap out the existing mounted widget hit walker.
