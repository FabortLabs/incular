import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'a blank translucent surface can drag but does not receive wheel signals',
    (tester) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);
      var tapped = false;
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Stack(
            children: [
              Positioned.fill(
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTap: () => tapped = true,
                  child: const SizedBox(height: 300),
                ),
              ),
              Positioned.fill(
                child: SingleChildScrollView(
                  hitTestBehavior: HitTestBehavior.translucent,
                  controller: controller,
                  child: const SizedBox(height: 1200),
                ),
              ),
            ],
          ),
        ),
      );
      const point = Offset(400, 400);
      await tester.sendEventToBinding(
        const PointerScrollEvent(position: point, scrollDelta: Offset(0, 72)),
      );
      await tester.pump();
      expect(controller.offset, 0);
      final drag = await tester.startGesture(point);
      await drag.moveBy(
        const Offset(0, -80),
        timeStamp: const Duration(milliseconds: 20),
      );
      await drag.moveBy(
        const Offset(0, -80),
        timeStamp: const Duration(milliseconds: 40),
      );
      expect(controller.offset, 80);
      await drag.up(timeStamp: const Duration(milliseconds: 60));
      expect(tapped, isFalse);
    },
  );
}
