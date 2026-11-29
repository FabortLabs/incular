import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'looping selection reports wrapped labels but deduplicates physical rows',
    (WidgetTester tester) async {
      final FixedExtentScrollController controller =
          FixedExtentScrollController();
      addTearDown(controller.dispose);
      final List<int> selected = <int>[];
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: ListWheelScrollView.useDelegate(
            controller: controller,
            itemExtent: 100,
            childDelegate: ListWheelChildLoopingListDelegate(
              children: <Widget>[
                for (int row = 0; row < 10; row++) const Placeholder(),
              ],
            ),
            onSelectedItemChanged: selected.add,
          ),
        ),
      );
      expect(selected, isEmpty);
      for (final int row in <int>[-1, 9, 10, 10]) {
        controller.jumpTo(row * 100.0);
        await tester.pump();
        expect(controller.selectedItem, row);
      }
      expect(selected, <int>[9, 9, 0]);
    },
  );

  testWidgets('signed selection waits until the touch scroll ends', (
    WidgetTester tester,
  ) async {
    final FixedExtentScrollController controller = FixedExtentScrollController(
      initialItem: -10,
    );
    addTearDown(controller.dispose);
    final List<int> selected = <int>[];
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ListWheelScrollView.useDelegate(
          controller: controller,
          physics: const FixedExtentScrollPhysics(),
          itemExtent: 100,
          childDelegate: ListWheelChildBuilderDelegate(
            builder: (BuildContext context, int row) {
              return const Placeholder();
            },
          ),
          changeReportingBehavior: ChangeReportingBehavior.onScrollEnd,
          onSelectedItemChanged: selected.add,
        ),
      ),
    );
    expect(selected, isEmpty);
    final TestGesture finger = await tester.startGesture(
      const Offset(400, 300),
    );
    await finger.moveBy(const Offset(0, 190));
    await tester.pump();
    expect(controller.selectedItem, -12);
    expect(selected, isEmpty);
    await finger.up();
    await tester.pumpAndSettle();
    expect(controller.offset, closeTo(-1200, 1));
    expect(selected, <int>[-12]);
  });
}
