import 'package:flutter/gestures.dart' show DragStartBehavior;
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('track notifications as a reentrant drive gives way to a hold', (tester) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final events = <String>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: NotificationListener<ScrollNotification>(
          onNotification: (notification) {
            events.add('${notification.runtimeType}:${notification.metrics.pixels}');
            controller.position.animateTo(
              100,
              duration: const Duration(seconds: 1),
              curve: Curves.linear,
            );
            return true;
          },
          child: ListView(
            controller: controller,
            dragStartBehavior: DragStartBehavior.down,
            children: List.generate(80, (i) => Text('$i', textDirection: TextDirection.ltr)),
          ),
        ),
      ),
    );
    final scrollable = find.byType(Scrollable);
    await tester.drag(scrollable, const Offset(0, 1));
    await tester.pump();
    expect(events, [
      'ScrollStartNotification:0.0',
      'UserScrollNotification:0.0',
      'OverscrollNotification:0.0',
    ]);
    events.clear();
    await tester.pump(const Duration(milliseconds: 500));
    expect(controller.offset, 50);
    expect(events, ['ScrollUpdateNotification:50.0']);
    events.clear();
    final gesture = await tester.startGesture(tester.getCenter(scrollable));
    expect(events, [
      'ScrollEndNotification:50.0',
      'UserScrollNotification:50.0',
      'ScrollStartNotification:50.0',
    ]);
    events.clear();
    await gesture.moveBy(const Offset(0, 30));
    expect(events, ['UserScrollNotification:50.0', 'ScrollUpdateNotification:20.0']);
    events.clear();
    await gesture.up();
    expect(events, isEmpty);
    events.clear();
    await tester.pump(const Duration(milliseconds: 500));
    expect(controller.offset, 20);
    expect(events, isEmpty);
  });
}
