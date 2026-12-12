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
  testWidgets('The top automatic scrollbar owns an overlapping mouse drag', (
    tester,
  ) async {
    final below = ScrollController();
    final above = ScrollController();
    addTearDown(below.dispose);
    addTearDown(above.dispose);
    Widget view(ScrollController controller, Color color) =>
        SingleChildScrollView(
          controller: controller,
          child: ColoredBox(
            color: color,
            child: const SizedBox(width: 4000, height: 4000),
          ),
        );
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: MediaQuery(
          data: const MediaQueryData(),
          child: ScrollConfiguration(
            behavior: const LinuxScrollBehavior(),
            child: Stack(
              fit: StackFit.expand,
              children: [
                view(below, const Color(0xFF000000)),
                view(above, const Color(0xFFFFFFFF)),
              ],
            ),
          ),
        ),
      ),
    );
    expect(find.byType(RawScrollbar), findsNWidgets(2));
    below.jumpTo(20);
    above.jumpTo(20);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    final mouse = await tester.startGesture(
      const Offset(797, 45),
      kind: PointerDeviceKind.mouse,
    );
    await mouse.moveBy(const Offset(0, 24));
    await tester.pump();
    await mouse.up();
    await tester.pump();
    expect(below.offset, 20);
    expect(above.offset, closeTo(180, 0.01));
  });
}
