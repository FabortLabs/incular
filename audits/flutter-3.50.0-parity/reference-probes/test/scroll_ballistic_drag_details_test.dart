import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a fling retires without the original drag end details', (
    tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final received = <ScrollNotification>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: NotificationListener<ScrollNotification>(
          onNotification: (notice) {
            received.add(notice);
            return false;
          },
          child: SingleChildScrollView(
            controller: controller,
            physics: const ClampingScrollPhysics(),
            child: const SizedBox(height: 2400),
          ),
        ),
      ),
    );
    final gesture = await tester.startGesture(const Offset(100, 350));
    for (var i = 1; i <= 8; i++) {
      final time = Duration(milliseconds: 10 * i);
      await gesture.moveTo(
        Offset(100, 350 - 20 * i.toDouble()),
        timeStamp: time,
      );
      await tester.pump(const Duration(milliseconds: 10));
    }
    await gesture.up(timeStamp: const Duration(milliseconds: 90));
    final atRelease = controller.offset;
    expect(atRelease, 160);
    expect(
      received.whereType<ScrollStartNotification>().single.dragDetails,
      isNotNull,
    );
    expect(
      received.whereType<ScrollUpdateNotification>().last.dragDetails,
      isNotNull,
    );
    expect(received.whereType<ScrollEndNotification>(), isEmpty);
    await tester.pumpAndSettle();
    expect(controller.offset, greaterThan(atRelease));
    final end = received.whereType<ScrollEndNotification>().single;
    expect(end.dragDetails, isNull);
  });
}
