import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final extent in <double?>[null, 100]) {
    testWidgets(
      'An open ListView resolves its extent at the first null (itemExtent=$extent)',
      (WidgetTester tester) async {
        final controller = ScrollController();
        addTearDown(controller.dispose);
        final calls = <int>[];
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: ListView.builder(
              controller: controller,
              itemExtent: extent,
              itemBuilder: (BuildContext context, int i) {
                calls.add(i);
                return i < 12
                    ? SizedBox(key: ValueKey<int>(i), height: 100)
                    : null;
              },
            ),
          ),
        );
        expect(controller.position.maxScrollExtent, double.infinity);
        expect(calls, List<int>.generate(9, (int i) => i));

        controller.jumpTo(600);
        await tester.pumpAndSettle();
        expect(controller.position.maxScrollExtent, 600);
        expect(controller.position.pixels, 600);
        expect(calls, List<int>.generate(13, (int i) => i));
      },
    );
  }
}
