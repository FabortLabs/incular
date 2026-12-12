import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

FixedScrollMetrics position(double pixels, double end, {double start = 0}) {
  return FixedScrollMetrics(
    minScrollExtent: start,
    maxScrollExtent: end,
    pixels: pixels,
    viewportDimension: 100,
    axisDirection: AxisDirection.down,
    devicePixelRatio: 1,
  );
}

void main() {
  test('range maintenance leaves the current driven position alone', () {
    const physics = RangeMaintainingScrollPhysics();
    for (final (old, revised, idle) in [
      (position(90, 100), position(90, 60), 60.0),
      (position(120, 100), position(120, 60), 80.0),
      (position(-20, 100), position(-20, 100, start: 40), 20.0),
    ]) {
      for (final velocity in <double>[0, -300, 300]) {
        expect(
          physics.adjustPositionForNewDimensions(
            oldPosition: old,
            newPosition: revised,
            isScrolling: true,
            velocity: velocity,
          ),
          velocity == 0 ? idle : revised.pixels,
        );
      }
    }
  });

  testWidgets(
    'shrinking a driven ListView preserves pixels on the layout frame',
    (WidgetTester tester) async {
      await tester.binding.setSurfaceSize(const Size(100, 100));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final controller = ScrollController();
      final observed = <ScrollNotification>[];
      Widget list(int count) => Directionality(
        textDirection: TextDirection.ltr,
        child: NotificationListener<ScrollNotification>(
          onNotification: (notification) {
            observed.add(notification);
            return false;
          },
          child: ListView(
            controller: controller,
            itemExtent: 25,
            physics: const RangeMaintainingScrollPhysics(
              parent: ClampingScrollPhysics(),
            ),
            children: List<Widget>.filled(count, const SizedBox.expand()),
          ),
        ),
      );
      await tester.pumpWidget(list(8));
      expect(controller.position.maxScrollExtent, 100);
      controller.jumpTo(70);
      await tester.pump();
      final drive = controller.animateTo(
        100,
        duration: const Duration(milliseconds: 300),
        curve: Curves.linear,
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 200));
      expect(controller.offset, 90);
      await tester.pumpWidget(list(6));
      expect(controller.position.maxScrollExtent, 50);
      expect(controller.offset, 90);

      // The next sample moves farther outside the new extent, so the
      // position rejects it and interrupts this driven activity.
      observed.clear();
      await tester.pump(const Duration(milliseconds: 16));
      expect(controller.offset, 90);
      expect(controller.position.isScrollingNotifier.value, isFalse);
      expect(observed.whereType<ScrollUpdateNotification>(), isEmpty);
      final overflow = observed.whereType<OverscrollNotification>().single;
      expect(overflow.overscroll, closeTo(1.6, 1e-9));
      expect(overflow.velocity, closeTo(100, 1e-6));
      expect(overflow.metrics.pixels, 90);
      expect(observed.whereType<ScrollEndNotification>(), hasLength(1));
      await drive;
      await tester.pumpAndSettle();
      expect(controller.offset, 90);
      await tester.pumpWidget(const SizedBox());
      controller.dispose();
    },
  );
}
