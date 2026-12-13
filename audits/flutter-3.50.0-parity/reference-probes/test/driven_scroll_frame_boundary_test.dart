import 'package:flutter/animation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Future<ScrollController> mount(
  WidgetTester tester,
  List<String> events, {
  Widget child = const SizedBox(width: 1000, height: 1000),
}) async {
  final controller = ScrollController();
  addTearDown(controller.dispose);
  await tester.pumpWidget(
    NotificationListener<ScrollNotification>(
      onNotification: (ScrollNotification notice) {
        if (notice is ScrollStartNotification) {
          events.add('start');
        } else if (notice is ScrollUpdateNotification) {
          events.add('update');
        } else if (notice is ScrollEndNotification) {
          events.add('end');
        }
        return false;
      },
      child: SingleChildScrollView(controller: controller, child: child),
    ),
  );
  return controller;
}

void main() {
  testWidgets(
    'Jump to current pixels cancels an unpumped drive without updating',
    (tester) async {
      final events = <String>[];
      final controller = await mount(tester, events);
      final complete = controller.animateTo(
        100,
        duration: const Duration(seconds: 1),
        curve: Curves.linear,
      );
      expect(controller.position.isScrollingNotifier.value, isTrue);
      expect(events, ['start']);
      controller.jumpTo(controller.offset);
      expect(controller.position.isScrollingNotifier.value, isFalse);
      expect(events, ['start', 'end']);
      await tester.pump(const Duration(seconds: 2));
      await complete;
      expect(events, ['start', 'end']);
      expect(controller.offset, 0);
    },
  );

  testWidgets('Touch holds an unpumped drive before the ticker moves', (
    tester,
  ) async {
    final events = <String>[];
    final controller = await mount(tester, events);
    final complete = controller.animateTo(
      100,
      duration: const Duration(seconds: 1),
      curve: Curves.linear,
    );
    expect(events, ['start']);
    final gesture = await tester.startGesture(const Offset(100, 100));
    // The first End is the drive, followed by the separate winning drag.
    expect(events, ['start', 'end', 'start']);
    await tester.pump(const Duration(seconds: 2));
    await complete;
    expect(controller.offset, 0);
    await gesture.up();
    expect(events, ['start', 'end', 'start', 'end']);
  });

  testWidgets('A stop tap before the first tick does not reach the child', (
    tester,
  ) async {
    var taps = 0;
    final controller = await mount(
      tester,
      <String>[],
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () => taps++,
        child: const SizedBox(width: 1000, height: 1000),
      ),
    );
    final complete = controller.animateTo(
      100,
      duration: const Duration(seconds: 1),
      curve: Curves.linear,
    );
    await tester.tapAt(const Offset(100, 100));
    expect(taps, 0);
    await tester.pump(const Duration(seconds: 1));
    await complete;
    expect(controller.offset, 0);
    await tester.tapAt(const Offset(100, 100));
    expect(taps, 1);
  });
}
