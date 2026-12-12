import 'package:flutter/rendering.dart' show ScrollDirection;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Widget scene(
  ScrollController controller,
  List<ScrollNotification> log, {
  required Axis axis,
  required bool reverse,
}) => Directionality(
  textDirection: TextDirection.ltr,
  child: Align(
    alignment: Alignment.topLeft,
    child: SizedBox(
      width: axis == Axis.vertical ? 200 : 100,
      height: axis == Axis.vertical ? 100 : 40,
      child: NotificationListener<ScrollNotification>(
        onNotification: (event) {
          log.add(event);
          return false;
        },
        child: SingleChildScrollView(
          controller: controller,
          scrollDirection: axis,
          reverse: reverse,
          physics: const ClampingScrollPhysics(),
          child: SizedBox(
            width: axis == Axis.vertical ? 200 : 300,
            height: axis == Axis.vertical ? 300 : 40,
          ),
        ),
      ),
    ),
  ),
);

void verify(
  List<ScrollNotification> log,
  ScrollDirection direction,
  List<double> offsets,
) {
  expect(log.map((event) => event.runtimeType), [
    ScrollStartNotification,
    UserScrollNotification,
    for (final _ in offsets) ScrollUpdateNotification,
    ScrollEndNotification,
    UserScrollNotification,
  ]);
  expect(
    log.whereType<UserScrollNotification>().map((event) => event.direction),
    [direction, ScrollDirection.idle],
  );
  expect(
    log.whereType<ScrollUpdateNotification>().map(
      (event) => event.metrics.pixels,
    ),
    offsets,
  );
}

void main() {
  for (final axis in Axis.values) {
    testWidgets(
      'reversed ${axis.name} touch reports direction once and then idle',
      (tester) async {
        final controller = ScrollController(initialScrollOffset: 100);
        addTearDown(controller.dispose);
        final log = <ScrollNotification>[];
        await tester.pumpWidget(
          scene(controller, log, axis: axis, reverse: true),
        );
        final points = axis == Axis.vertical
            ? [
                const Offset(50, 30),
                const Offset(50, 52),
                const Offset(50, 74),
                const Offset(50, 96),
              ]
            : [
                const Offset(70, 20),
                const Offset(48, 20),
                const Offset(26, 20),
              ];
        final gesture = await tester.startGesture(points.first);
        for (var i = 1; i < points.length; i++) {
          await gesture.moveTo(
            points[i],
            timeStamp: Duration(milliseconds: 10 * i),
          );
          await tester.pump(const Duration(milliseconds: 10));
        }
        await gesture.moveTo(
          points.last,
          timeStamp: const Duration(seconds: 1),
        );
        await tester.pump(const Duration(seconds: 1));
        await gesture.up(timeStamp: const Duration(seconds: 2));
        await tester.pumpAndSettle();
        if (axis == Axis.vertical) {
          verify(log, ScrollDirection.reverse, [122, 144, 166]);
        } else {
          verify(log, ScrollDirection.forward, [78, 56]);
        }
      },
    );
  }

  testWidgets('cancelling a moving touch ends once and reports idle', (
    tester,
  ) async {
    final controller = ScrollController(initialScrollOffset: 100);
    addTearDown(controller.dispose);
    final log = <ScrollNotification>[];
    await tester.pumpWidget(
      scene(controller, log, axis: Axis.vertical, reverse: false),
    );
    final gesture = await tester.startGesture(const Offset(50, 30));
    await gesture.moveTo(
      const Offset(50, 52),
      timeStamp: const Duration(milliseconds: 10),
    );
    await tester.pump(const Duration(milliseconds: 10));
    await gesture.cancel(timeStamp: const Duration(milliseconds: 20));
    await tester.pumpAndSettle();
    verify(log, ScrollDirection.forward, [78]);
    final details = log.whereType<ScrollEndNotification>().single.dragDetails!;
    expect(details.globalPosition, const Offset(50, 52));
    expect(details.localPosition, const Offset(50, 52));
    expect(details.velocity.pixelsPerSecond, Offset.zero);
  });
}
