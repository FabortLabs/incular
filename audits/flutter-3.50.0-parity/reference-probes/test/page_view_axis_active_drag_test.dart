import 'dart:ui' show PointerDeviceKind;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'A PageView axis switch leaves a stale drag in the new recognizer',
    (tester) async {
      final controller = PageController(initialPage: 2);
      addTearDown(controller.dispose);
      Future<void> mount(Axis axis) => tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              width: 200,
              height: 120,
              child: PageView(
                controller: controller,
                pageSnapping: false,
                scrollDirection: axis,
                children: List.generate(6, (index) => const SizedBox.expand()),
              ),
            ),
          ),
        ),
      );
      await mount(Axis.horizontal);
      final old = await tester.startGesture(
        const Offset(130, 80),
        kind: PointerDeviceKind.touch,
      );
      await old.moveBy(const Offset(-30, 0));
      await tester.pump(const Duration(milliseconds: 20));
      await old.moveBy(const Offset(-25, 0));
      await tester.pump(const Duration(milliseconds: 20));
      final double horizontal = controller.offset;
      expect(horizontal, greaterThan(400));

      await mount(Axis.vertical);
      final double vertical = controller.offset;
      expect(vertical, closeTo(horizontal * .6, .00001));
      await old.moveBy(const Offset(0, -30));
      await tester.pump(const Duration(milliseconds: 20));
      expect(controller.offset, vertical);
      await old.up();
      await tester.pump(const Duration(milliseconds: 300));
      expect(controller.offset, vertical);

      final previous = FlutterError.onError;
      final errors = <FlutterErrorDetails>[];
      FlutterError.onError = errors.add;
      try {
        final wrong = await tester.startGesture(const Offset(130, 80));
        await wrong.moveBy(const Offset(-30, 0));
        await tester.pump(const Duration(milliseconds: 20));
        await wrong.moveBy(const Offset(-25, 0));
        await tester.pump(const Duration(milliseconds: 20));
        expect(controller.offset, vertical);
        await wrong.up();

        final current = await tester.startGesture(const Offset(130, 80));
        await current.moveBy(const Offset(0, -30));
        await tester.pump(const Duration(milliseconds: 20));
        await current.moveBy(const Offset(0, -25));
        await tester.pump(const Duration(milliseconds: 20));
        expect(controller.offset, greaterThan(vertical));
        await current.cancel();
      } finally {
        FlutterError.onError = previous;
      }
      expect(errors, hasLength(2));
      expect(
        errors.map((details) => details.exceptionAsString()),
        everyElement(contains('_drag == null')),
      );
      expect(
        errors[0].stack.toString(),
        contains('ScrollableState._handleDragDown'),
      );
      expect(
        errors[1].stack.toString(),
        contains('ScrollableState._handleDragStart'),
      );
    },
  );
}
