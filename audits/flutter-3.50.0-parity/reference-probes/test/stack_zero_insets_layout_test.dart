import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('four zero insets fill the stack and use half-open hit edges', (
    WidgetTester tester,
  ) async {
    const fill = ValueKey('fill');
    var presses = 0;
    Widget scene(double width, double height) => Directionality(
      textDirection: TextDirection.ltr,
      child: Align(
        alignment: Alignment.topLeft,
        child: SizedBox(
          width: width,
          height: height,
          child: Stack(
            children: [
              Positioned(
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
                child: Listener(
                  key: fill,
                  behavior: HitTestBehavior.opaque,
                  onPointerDown: (_) => presses++,
                  child: const SizedBox(width: 13, height: 7),
                ),
              ),
            ],
          ),
        ),
      ),
    );

    RenderBox? retained;
    for (final (width, height) in [(100.0, 100.0), (80.0, 120.0)]) {
      await tester.pumpWidget(scene(width, height));
      final found = find.byKey(fill);
      final render = tester.renderObject<RenderBox>(found);
      retained ??= render;
      expect(render, same(retained));
      expect(tester.getRect(found), Rect.fromLTWH(0, 0, width, height));
      final before = presses;
      await tester.tapAt(Offset(width - 0.25, height - 0.25));
      await tester.tapAt(Offset(width, height - 0.25));
      await tester.tapAt(Offset(width - 0.25, height));
      expect(presses, before + 1);
    }
  });
}
