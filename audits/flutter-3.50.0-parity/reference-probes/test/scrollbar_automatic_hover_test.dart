import 'dart:ui' show PointerDeviceKind;

import 'package:flutter/foundation.dart' show TargetPlatform;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class LinuxScrollBehavior extends ScrollBehavior {
  const LinuxScrollBehavior();

  @override
  TargetPlatform getPlatform(BuildContext context) => TargetPlatform.linux;
}

void main() {
  for (final afterRelease in [false, true]) {
    testWidgets(
      'Desktop automatic scrollbar honors real hover (release: $afterRelease)',
      (tester) async {
        final controller = ScrollController();
        addTearDown(controller.dispose);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: MediaQuery(
              data: const MediaQueryData(),
              child: ScrollConfiguration(
                behavior: const LinuxScrollBehavior(),
                child: SingleChildScrollView(
                  controller: controller,
                  child: const SizedBox(width: 4000, height: 4000),
                ),
              ),
            ),
          ),
        );
        final bar = find.byType(RawScrollbar);
        expect(bar, findsOneWidget);
        final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
        await mouse.addPointer(location: const Offset(750, 5));
        addTearDown(mouse.removePointer);

        if (afterRelease) {
          final drag = await tester.startGesture(
            tester.getCenter(find.byType(SingleChildScrollView)),
          );
          await drag.moveBy(const Offset(0, -20));
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 500));
          await drag.up();
          await mouse.moveTo(const Offset(795, 5));
          // Do not insert a frame between the input events.
        } else {
          await mouse.moveTo(const Offset(795, 5));
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 300));
          controller.jumpTo(20);
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 290));
          await mouse.moveTo(const Offset(796, 6));
        }
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 1300));
        await tester.pump(const Duration(milliseconds: 400));
        expect(
          bar,
          paints
            ..rect(rect: const Rect.fromLTRB(794, 0, 800, 600))
            ..rect(
              rect: const Rect.fromLTRB(794, 3, 800, 93),
              color: const Color(0x66BCBCBC),
            ),
        );
      },
    );
  }
}
