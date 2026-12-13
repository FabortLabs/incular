import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('swapping a scroll controller keeps the accepted touch drag', (
    WidgetTester tester,
  ) async {
    final first = ScrollController(initialScrollOffset: 100);
    final next = ScrollController(initialScrollOffset: 450);
    addTearDown(first.dispose);
    addTearDown(next.dispose);
    final trace = <String>[];
    const content = ValueKey('content');
    Widget scene(ScrollController controller) => Directionality(
      textDirection: TextDirection.ltr,
      child: NotificationListener<ScrollNotification>(
        onNotification: (event) {
          if (event is ScrollStartNotification) trace.add('start');
          if (event is ScrollEndNotification) trace.add('end');
          return false;
        },
        child: SingleChildScrollView(
          controller: controller,
          dragStartBehavior: DragStartBehavior.down,
          physics: const ClampingScrollPhysics(),
          child: const SizedBox(key: content, width: 800, height: 2000),
        ),
      ),
    );
    await tester.pumpWidget(scene(first));
    final position = first.position;
    final drag = await tester.startGesture(const Offset(400, 300));
    await drag.moveBy(const Offset(0, -40));
    await tester.pump();
    expect(first.offset, 140);
    expect(trace, ['start']);
    await tester.pumpWidget(scene(next));
    expect(first.hasClients, isFalse);
    expect(next.position, same(position));
    expect(next.position.isScrollingNotifier.value, isTrue);
    expect(next.offset, 140);
    expect(trace, ['start']);

    await drag.moveBy(const Offset(0, -30));
    await tester.pump();
    expect(next.offset, 170);
    expect(tester.getTopLeft(find.byKey(content)), const Offset(0, -170));
    await tester.pump(const Duration(milliseconds: 100));
    await drag.cancel();
    await tester.pump();
    expect(trace, ['start', 'end']);
    expect(next.offset, 170);
  });
}
