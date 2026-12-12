import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Releasing a selection drag stops mid-extent edge scrolling', (
    WidgetTester tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: SelectionArea(
          child: ListView.builder(
            controller: controller,
            itemCount: 100,
            itemExtent: 48,
            itemBuilder: (_, int index) => Text('Item $index'),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    final gesture = await tester.startGesture(
      tester.getTopLeft(find.text('Item 0')) + const Offset(10, 10),
      kind: PointerDeviceKind.mouse,
    );
    addTearDown(gesture.removePointer);
    await tester.pump();
    final rect = tester.getRect(find.byType(ListView));
    await gesture.moveTo(Offset(rect.center.dx, rect.bottom + 20));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(controller.offset, greaterThan(0));
    expect(controller.offset, lessThan(controller.position.maxScrollExtent));

    final released = controller.offset;
    await gesture.up();
    // A scheduled leg may not have received its first frame when the
    // pointer is released. Allow it to start and finish, but no loop.
    await tester.pumpAndSettle(
      const Duration(milliseconds: 33),
      EnginePhase.sendSemanticsUpdate,
      const Duration(seconds: 2),
    );
    final stopped = controller.offset;
    expect(stopped - released, inInclusiveRange(0, 20));
    expect(stopped, greaterThan(0));
    expect(stopped, lessThan(controller.position.maxScrollExtent));
    await tester.pump(const Duration(milliseconds: 100));
    expect(controller.offset, stopped);
    await tester.pump(const Duration(milliseconds: 300));
    expect(controller.offset, stopped);
  });
}
