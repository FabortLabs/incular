import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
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

class MultiProbeDelegate extends MultiChildLayoutDelegate {
  int sizes = 0;
  int layouts = 0;

  @override
  Size getSize(BoxConstraints constraints) {
    sizes++;
    return const Size(50, 40);
  }

  @override
  void performLayout(Size size) {
    layouts++;
    layoutChild('item', BoxConstraints.loose(size));
    positionChild('item', const Offset(3, 4));
  }

  @override
  bool shouldRelayout(MultiProbeDelegate oldDelegate) => true;
}

class IntrinsicProbe extends SingleChildLayoutDelegate {
  final List<BoxConstraints> sizes = [];
  int childLayouts = 0;

  @override
  Size getSize(BoxConstraints bounds) {
    sizes.add(bounds);
    return Size(
      bounds.hasBoundedHeight ? bounds.maxHeight / 2 : 50,
      bounds.hasBoundedWidth ? bounds.maxWidth / 4 : 40,
    );
  }

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints bounds) {
    childLayouts++;
    return bounds;
  }

  @override
  bool shouldRelayout(IntrinsicProbe oldDelegate) => true;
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
  test(
    'custom multi-child dry layout sizes the delegate without laying out slots',
    () {
      final delegate = MultiProbeDelegate();
      final child = RenderConstrainedBox(
        additionalConstraints: const BoxConstraints.tightFor(
          width: 5,
          height: 7,
        ),
      );
      final box = RenderCustomMultiChildLayoutBox(
        delegate: delegate,
        children: [child],
      );
      (child.parentData! as MultiChildLayoutParentData).id = 'item';
      const bounds = BoxConstraints(maxWidth: 100, maxHeight: 100);
      const capped = BoxConstraints(maxWidth: 32, maxHeight: 25);
      expect(box.getDryLayout(bounds), const Size(50, 40));
      expect(box.hasSize, false);
      expect(child.hasSize, false);
      expect(delegate.sizes, 1);
      expect(delegate.layouts, 0);
      box.layout(bounds);
      expect(box.size, const Size(50, 40));
      expect(child.size, const Size(5, 7));
      expect(box.getDryLayout(capped), const Size(32, 25));
      expect(box.size, const Size(50, 40));
      expect(child.size, const Size(5, 7));
      expect(delegate.sizes, 3);
      expect(delegate.layouts, 1);
      box.remove(child);
      child.dispose();
      box.dispose();
    },
  );

  testWidgets(
    'custom intrinsics tighten only the finite cross axis and do not lay out the child',
    (tester) async {
      final query = IntrinsicProbe();
      final render = RenderCustomSingleChildLayoutBox(delegate: query);
      expect(render.getMaxIntrinsicWidth(60), 30);
      expect(render.getMinIntrinsicHeight(120), 30);
      expect(render.getMinIntrinsicWidth(double.infinity), 50);
      expect(query.sizes, [
        const BoxConstraints.tightFor(height: 60),
        const BoxConstraints.tightFor(width: 120),
        const BoxConstraints(),
      ]);
      expect(query.childLayouts, 0);
      render.dispose();

      final mounted = IntrinsicProbe();
      await tester.pumpWidget(
        Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 100, maxHeight: 60),
            child: IntrinsicWidth(
              child: CustomSingleChildLayout(
                delegate: mounted,
                child: const SizedBox.shrink(),
              ),
            ),
          ),
        ),
      );
      expect(tester.getSize(find.byType(IntrinsicWidth)), const Size(30, 7.5));
      expect(mounted.sizes, [
        const BoxConstraints.tightFor(height: 60),
        const BoxConstraints(minWidth: 30, maxWidth: 30, maxHeight: 60),
      ]);
      expect(mounted.childLayouts, 1);
    },
  );
}
