import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('typed resize notifications bypass scroll activity listeners', (
    tester,
  ) async {
    final metrics = <ScrollMetricsNotification>[];
    final activity = <ScrollNotification>[];
    final outer = <Notification>[];

    Widget scene(double height) => Directionality(
      textDirection: TextDirection.ltr,
      child: NotificationListener<Notification>(
        onNotification: (notice) {
          outer.add(notice);
          return false;
        },
        child: NotificationListener<ScrollNotification>(
          onNotification: (notice) {
            activity.add(notice);
            return false;
          },
          child: NotificationListener<ScrollMetricsNotification>(
            onNotification: (notice) {
              metrics.add(notice);
              return true;
            },
            child: SingleChildScrollView(child: SizedBox(height: height)),
          ),
        ),
      ),
    );

    await tester.pumpWidget(scene(1200));
    expect(activity, isEmpty);
    expect(outer, isEmpty);
    final first = metrics.single;
    expect(first.depth, 0);
    expect(first.metrics.extentTotal, 1200);
    final update = first.asScrollUpdate();
    expect(update.depth, first.depth);
    expect(update.metrics, same(first.metrics));
    expect(update.scrollDelta, isNull);
    expect(update.dragDetails, isNull);

    final gesture = await tester.startGesture(const Offset(100, 100));
    await tester.pump(const Duration(seconds: 1));
    await gesture.moveBy(const Offset(-10, -10));
    await tester.pump(const Duration(seconds: 1));
    await gesture.up();
    await tester.pump(const Duration(seconds: 1));
    expect(metrics, hasLength(1));
    expect(activity.map((n) => n.runtimeType), [
      ScrollStartNotification,
      UserScrollNotification,
      ScrollUpdateNotification,
      ScrollEndNotification,
      UserScrollNotification,
    ]);
    expect(outer, activity);
    activity.clear();
    outer.clear();

    await tester.pumpWidget(scene(500));
    expect(metrics, hasLength(2));
    expect(metrics.last.metrics.extentTotal, 600);
    expect(activity, isEmpty);
    expect(outer, isEmpty);
  });
}
