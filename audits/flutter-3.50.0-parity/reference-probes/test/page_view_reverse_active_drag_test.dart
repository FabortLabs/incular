import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Reversing PageView keeps the active contact but flips its physical delta',
    (tester) async {
      final controller = PageController(initialPage: 2);
      addTearDown(controller.dispose);
      Future<void> mount(bool reverse) => tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 200,
              height: 120,
              child: PageView(
                controller: controller,
                reverse: reverse,
                pageSnapping: false,
                children: List.generate(6, (_) => const SizedBox.expand()),
              ),
            ),
          ),
        ),
      );
      await mount(false);
      final finger = await tester.startGesture(const Offset(140, 70));
      await finger.moveBy(
        const Offset(-30, 0),
        timeStamp: const Duration(milliseconds: 20),
      );
      await tester.pump(const Duration(milliseconds: 20));
      await finger.moveBy(
        const Offset(-25, 0),
        timeStamp: const Duration(milliseconds: 40),
      );
      await tester.pump(const Duration(milliseconds: 20));
      final double before = controller.offset;
      expect(before, greaterThan(400));
      await mount(true);
      expect(controller.offset, before);

      await finger.moveBy(
        const Offset(-20, 0),
        timeStamp: const Duration(milliseconds: 60),
      );
      await tester.pump(const Duration(milliseconds: 20));
      expect(controller.offset, before - 20);
      await finger.moveBy(
        const Offset(10, 0),
        timeStamp: const Duration(milliseconds: 80),
      );
      await tester.pump(const Duration(milliseconds: 20));
      expect(controller.offset, before - 10);
      for (final int ms in [100, 120, 140]) {
        await finger.moveBy(
          const Offset(-20, 0),
          timeStamp: Duration(milliseconds: ms),
        );
        await tester.pump(const Duration(milliseconds: 20));
      }
      final double release = controller.offset;
      await finger.up(timeStamp: const Duration(milliseconds: 160));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 100));
      expect(controller.offset, lessThan(release));
    },
  );
}
