import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

class ProbeDelegate extends SingleChildLayoutDelegate {
  int sizes = 0;
  int childConstraints = 0;

  @override
  Size getSize(BoxConstraints constraints) {
    sizes++;
    return const Size(50, 40);
  }

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) {
    childConstraints++;
    return constraints;
  }

  @override
  bool shouldRelayout(ProbeDelegate oldDelegate) => true;
}

void main() {
  test(
    'custom single-child dry layout measures the delegate, not the child',
    () {
      final delegate = ProbeDelegate();
      final child = RenderConstrainedBox(
        additionalConstraints: const BoxConstraints.tightFor(
          width: 5,
          height: 7,
        ),
      );
      final box = RenderCustomSingleChildLayoutBox(
        delegate: delegate,
        child: child,
      );
      const bounds = BoxConstraints(maxWidth: 100, maxHeight: 100);
      const capped = BoxConstraints(maxWidth: 32, maxHeight: 25);
      expect(box.getDryLayout(bounds), const Size(50, 40));
      expect(box.hasSize, false);
      expect(child.hasSize, false);
      expect(delegate.sizes, 1);
      expect(delegate.childConstraints, 0);
      box.layout(bounds);
      expect(box.size, const Size(50, 40));
      expect(child.size, const Size(5, 7));
      expect(box.getDryLayout(capped), const Size(32, 25));
      expect(box.size, const Size(50, 40));
      expect(child.size, const Size(5, 7));
      expect(delegate.sizes, 3);
      expect(delegate.childConstraints, 1);
      box.child = null;
      child.dispose();
      box.dispose();
    },
  );
}
