import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a missing row bounds an unknown-length wheel', (tester) async {
    final controller = FixedExtentScrollController(initialItem: 3);
    addTearDown(controller.dispose);
    final visited = <int>{};
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: ListWheelScrollView.useDelegate(
          controller: controller,
          physics: const FixedExtentScrollPhysics(),
          itemExtent: 100,
          childDelegate: ListWheelChildBuilderDelegate(
            builder: (_, index) {
              visited.add(index);
              if (index < 0 || index > 5) {
                return null;
              }
              return SizedBox(key: ValueKey(index), width: 200, height: 100);
            },
          ),
        ),
      ),
    );
    expect(controller.selectedItem, 3);
    expect(controller.offset, 300);
    expect(visited, contains(6));
    expect(controller.position.maxScrollExtent, 500);

    controller.jumpToItem(20);
    await tester.pumpAndSettle();
    expect(controller.selectedItem, 5);
    expect(controller.offset, 500);
    expect(
      tester.getCenter(find.byKey(const ValueKey(5))),
      const Offset(400, 300),
    );
  });
}
