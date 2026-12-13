import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a held wheel contact keeps its cylindrical local coordinates', (
    WidgetTester tester,
  ) async {
    final ScrollController controller = ScrollController(
      initialScrollOffset: 106,
    );
    addTearDown(controller.dispose);
    final GlobalKey viewport = GlobalKey();
    final List<(int, Offset)> down = <(int, Offset)>[];
    final List<(int, Offset, Offset)> moved = <(int, Offset, Offset)>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox.square(
            key: viewport,
            dimension: 400,
            child: ListWheelScrollView(
              controller: controller,
              itemExtent: 60,
              useMagnifier: true,
              magnification: 1.5,
              overAndUnderCenterOpacity: 0.5,
              children: <Widget>[
                for (int i = 0; i < 6; i++)
                  Listener(
                    behavior: HitTestBehavior.opaque,
                    onPointerDown: (PointerDownEvent event) {
                      down.add((i, event.localPosition));
                    },
                    onPointerMove: (PointerMoveEvent event) {
                      moved.add((i, event.localPosition, event.localDelta));
                    },
                    child: const SizedBox(width: 100, child: Placeholder()),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
    final Offset origin = tester.getTopLeft(find.byKey(viewport));
    final TestGesture gesture = await tester.startGesture(
      origin + const Offset(200, 158),
    );
    expect(down.single.$1, 1);
    expect(down.single.$2.dx, closeTo(50, 0.001));
    expect(down.single.$2.dy, closeTo(35.81996, 0.001));

    controller.jumpTo(112);
    await tester.pump();
    await gesture.moveTo(origin + const Offset(205, 160));
    expect(moved.single.$1, 1);
    expect(moved.single.$2.dx, closeTo(55.02926, 0.001));
    expect(moved.single.$2.dy, closeTo(37.87771, 0.001));
    expect(moved.single.$3.dx, closeTo(5.02926, 0.001));
    expect(moved.single.$3.dy, closeTo(2.05776, 0.001));
    await gesture.up();
  });

  testWidgets('a wheel tap reports cylindrical local down and up positions', (
    WidgetTester tester,
  ) async {
    final controller = ScrollController(initialScrollOffset: 106);
    addTearDown(controller.dispose);
    final viewport = GlobalKey();
    final down = <(int, TapDownDetails)>[];
    final up = <(int, TapUpDetails)>[];
    final taps = <int>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: Center(
          child: SizedBox.square(
            key: viewport,
            dimension: 400,
            child: ListWheelScrollView(
              controller: controller,
              itemExtent: 60,
              useMagnifier: true,
              magnification: 1.5,
              overAndUnderCenterOpacity: 0.5,
              children: [
                for (var i = 0; i < 6; i++)
                  GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTapDown: (event) => down.add((i, event)),
                    onTapUp: (event) => up.add((i, event)),
                    onTap: () => taps.add(i),
                    child: const SizedBox(width: 100, child: Placeholder()),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
    final origin = tester.getTopLeft(find.byKey(viewport));
    final start = origin + const Offset(200, 158);
    final finish = origin + const Offset(205, 160);
    final gesture = await tester.startGesture(start);
    addTearDown(gesture.removePointer);
    await tester.pump(const Duration(milliseconds: 100));
    expect(down.single.$1, 1);
    expect(down.single.$2.globalPosition, start);
    expect(down.single.$2.localPosition.dx, closeTo(50, 0.001));
    expect(down.single.$2.localPosition.dy, closeTo(35.81996, 0.001));
    controller.jumpTo(112);
    await tester.pump();
    await gesture.moveTo(finish);
    await gesture.up();
    expect(taps, [1]);
    expect(up.single.$1, 1);
    expect(up.single.$2.globalPosition, finish);
    expect(up.single.$2.localPosition.dx, closeTo(55.02926, 0.001));
    expect(up.single.$2.localPosition.dy, closeTo(37.87771, 0.001));
  });
}
