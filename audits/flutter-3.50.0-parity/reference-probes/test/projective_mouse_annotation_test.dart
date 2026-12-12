import 'dart:ui' show PointerDeviceKind;

import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Mouse annotations localize transitions and hover endpoints under perspective',
    (WidgetTester tester) async {
      final received = <PointerEvent>[];
      await tester.pumpWidget(
        Align(
          alignment: Alignment.topLeft,
          child: Transform(
            transform: Matrix4.identity()..setEntry(3, 1, 0.01),
            child: MouseRegion(
              onEnter: received.add,
              onHover: received.add,
              onExit: received.add,
              cursor: SystemMouseCursors.grab,
              child: const SizedBox.square(dimension: 100),
            ),
          ),
        ),
      );
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: const Offset(140, 20));
      await mouse.moveTo(const Offset(20, 20));
      await mouse.moveTo(const Offset(30, 30));
      await mouse.moveTo(const Offset(80, 60));
      await tester.pump();
      expect(received, hasLength(4));
      expect(received[0], isA<PointerEnterEvent>());
      expect(received[1], isA<PointerHoverEvent>());
      expect(received[2], isA<PointerHoverEvent>());
      expect(received[3], isA<PointerExitEvent>());
      void near(Offset actual, double x, double y) {
        expect(actual.dx, closeTo(x, 0.00001));
        expect(actual.dy, closeTo(y, 0.00001));
      }

      near(received[0].localPosition, 25, 25);
      near(received[1].localPosition, 25, 25);
      near(received[2].localPosition, 300 / 7, 300 / 7);
      near(received[2].localDelta, 300 / 7 - 25, 300 / 7 - 25);
      expect(received[2].delta, const Offset(10, 10));
      near(received[3].localPosition, 200, 150);
      await mouse.removePointer();
    },
  );
}
