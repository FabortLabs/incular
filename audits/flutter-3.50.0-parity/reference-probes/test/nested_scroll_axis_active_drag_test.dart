import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A live vertical child drag does not cross into a reoriented parent',
    (tester) async {
      final outer = ScrollController();
      final inner = ScrollController(initialScrollOffset: 140);
      addTearDown(outer.dispose);
      addTearDown(inner.dispose);
      Future<void> mount(Axis axis) => tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox.square(
              dimension: 200,
              child: SingleChildScrollView(
                controller: outer,
                scrollDirection: axis,
                physics: const ClampingScrollPhysics(),
                child: Stack(
                  children: [
                    const SizedBox.square(dimension: 350),
                    SizedBox.square(
                      dimension: 150,
                      child: SingleChildScrollView(
                        controller: inner,
                        physics: const ClampingScrollPhysics(),
                        child: const SizedBox(width: 150, height: 300),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );

      await mount(Axis.vertical);
      final gesture = await tester.startGesture(const Offset(90, 70));
      await gesture.moveBy(const Offset(0, -22));
      await tester.pump(const Duration(milliseconds: 20));
      await gesture.moveBy(const Offset(0, -22));
      await tester.pump(const Duration(milliseconds: 20));
      expect(inner.offset, 150);
      expect(
        outer.offset,
        0,
        reason: 'Independent Flutter scrollables do not share the overflow',
      );
      final innerPosition = inner.position;
      expect(innerPosition.isScrollingNotifier.value, isTrue);

      await mount(Axis.horizontal);
      expect(inner.position, same(innerPosition));
      expect(innerPosition.isScrollingNotifier.value, isTrue);
      final horizontalOffset = outer.offset;
      await gesture.moveBy(const Offset(0, -22));
      await tester.pump(const Duration(milliseconds: 20));
      expect(outer.offset, horizontalOffset);

      await gesture.moveBy(const Offset(0, 25));
      await tester.pump(const Duration(milliseconds: 20));
      expect(inner.offset, 125, reason: 'The original inner drag still moves');
      await gesture.cancel();
      await tester.pump();

      final fresh = await tester.startGesture(const Offset(90, 70));
      await fresh.moveBy(const Offset(-25, 0));
      await tester.pump(const Duration(milliseconds: 20));
      await fresh.moveBy(const Offset(-25, 0));
      await tester.pump(const Duration(milliseconds: 20));
      expect(outer.offset, horizontalOffset + 25);
      await fresh.cancel();
    },
  );
}
