import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class StretchOnlyBehavior extends ScrollBehavior {
  const StretchOnlyBehavior();

  @override
  Widget buildOverscrollIndicator(
    BuildContext context,
    Widget child,
    ScrollableDetails details,
  ) => StretchingOverscrollIndicator(
    axisDirection: details.direction,
    clipBehavior: Clip.none,
    child: child,
  );
}

void main() {
  testWidgets('a stationary mouse tracks the spring moving its target away', (
    WidgetTester tester,
  ) async {
    expect(ui.ImageFilter.isShaderFilterSupported, isFalse);
    const global = Offset(506.5, 262.5);
    final events = <(String, Offset, Offset)>[];
    await tester.pumpWidget(
      MediaQuery(
        data: const MediaQueryData(size: Size(800, 600)),
        child: Directionality(
          textDirection: TextDirection.ltr,
          child: ScrollConfiguration(
            behavior: const StretchOnlyBehavior(),
            child: Center(
              child: SizedBox(
                width: 320,
                height: 200,
                child: SingleChildScrollView(
                  scrollDirection: Axis.horizontal,
                  physics: const ClampingScrollPhysics(),
                  clipBehavior: Clip.none,
                  child: SizedBox(
                    width: 800,
                    height: 200,
                    child: Stack(
                      children: [
                        Positioned(
                          left: 260,
                          top: 50,
                          child: MouseRegion(
                            onEnter: (e) => events.add((
                              'enter',
                              e.position,
                              e.localPosition,
                            )),
                            onExit: (e) => events.add((
                              'exit',
                              e.position,
                              e.localPosition,
                            )),
                            child: const SizedBox(width: 2, height: 25),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: global);
    addTearDown(mouse.removePointer);
    expect(events, isEmpty);
    final touch = await tester.startGesture(const Offset(400, 300));
    await touch.moveBy(const Offset(60, 0));
    await tester.pump(const Duration(milliseconds: 20));
    await touch.moveBy(const Offset(60, 0));
    await tester.pump(const Duration(milliseconds: 20));
    await tester.pump(const Duration(milliseconds: 300));
    await touch.up();
    await tester.pump(const Duration(milliseconds: 1));
    expect(events.map((e) => e.$1), ['enter']);
    await tester.pumpAndSettle();
    expect(events.map((e) => e.$1), ['enter', 'exit']);
    for (final (_, position, local) in events) {
      expect(position, global);
      expect(local.dx, inInclusiveRange(0, 2));
      expect(local.dy, closeTo(12.5, 0.001));
    }
  }, variant: TargetPlatformVariant.only(TargetPlatform.android));
}
