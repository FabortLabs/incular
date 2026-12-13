import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'ordinary wheel startup paints its transient out-of-range offset',
    (WidgetTester tester) async {
      final ScrollController controller = ScrollController(
        initialScrollOffset: 200,
      );
      addTearDown(controller.dispose);
      const ValueKey<String> row = ValueKey<String>('wheel row');
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: ListWheelScrollView(
            controller: controller,
            itemExtent: 100,
            children: const <Widget>[
              SizedBox(key: row, width: 200, child: Placeholder()),
            ],
          ),
        ),
      );

      expect(controller.position.minScrollExtent, 0);
      expect(controller.position.maxScrollExtent, 0);
      expect(controller.offset, 200);
      expect(tester.getCenter(find.byKey(row)).dy, closeTo(114.88297, 0.0001));
      await tester.pumpAndSettle();
      expect(controller.offset, closeTo(0, 0.01));
      expect(tester.getCenter(find.byKey(row)).dy, closeTo(300, 0.01));

      controller.jumpTo(300);
      await tester.pump();
      expect(controller.offset, 300);
      expect(tester.getCenter(find.byKey(row)).dy, closeTo(58.28952, 0.0001));
      await tester.pumpAndSettle();
      expect(controller.offset, closeTo(0, 0.01));
    },
  );
}
