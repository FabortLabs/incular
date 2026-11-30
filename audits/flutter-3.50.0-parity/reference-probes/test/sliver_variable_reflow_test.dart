// Supplemental witness for widgets/slivers_test.dart's inaccurate-offset case.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'mixed zero and nonzero rows retain the measured scroll history',
    (WidgetTester tester) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);
      bool skip = true;
      Widget? buildItem(BuildContext context, int index) =>
          !skip || index.isEven
          ? SizedBox(
              height: 96,
              child: Align(
                alignment: Alignment.centerLeft,
                child: Text('item$index', style: const TextStyle(fontSize: 72)),
              ),
            )
          : const SizedBox.shrink();
      Widget scene() => Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          controller: controller,
          slivers: <Widget>[
            SliverList.builder(itemCount: 30, itemBuilder: buildItem),
          ],
        ),
      );
      const offsets = [0.0, 750.0, 750.0, 500.0, 346.0, 288.0, 230.0, 0.0];
      const maxOffsets = [
        924.7058823529412,
        840.0,
        1800.0,
        1800.0,
        1896.0,
        2088.0,
        2280.0,
        2280.0,
      ];
      const visible = [
        [0, 2, 4, 6, 8, 10, 12],
        [14, 16, 18, 20, 22, 24, 26, 28],
        [12, 13, 14, 15, 16, 17, 18, 19],
        [10, 11, 12, 13, 14, 15, 16],
        [7, 8, 9, 10, 11, 12, 13],
        [5, 6, 7, 8, 9, 10, 11],
        [2, 3, 4, 5, 6, 7, 8],
        [0, 1, 2, 3, 4, 5, 6],
      ];
      void sample(int step) {
        final rows = [
          for (int index = 0; index < 30; index++)
            if (find.text('item$index').evaluate().isNotEmpty) index,
        ];
        expect(controller.offset, offsets[step], reason: 'step $step');
        expect(
          controller.position.maxScrollExtent,
          closeTo(maxOffsets[step], 1e-8),
          reason: 'step $step',
        );
        expect(rows, visible[step], reason: 'step $step');
      }

      await tester.pumpWidget(scene());
      sample(0);
      await tester.drag(find.byType(CustomScrollView), const Offset(0, -750));
      await tester.pump();
      sample(1);
      skip = false;
      await tester.pumpWidget(scene());
      sample(2);
      for (int step = 3; step <= 7; step++) {
        await tester.drag(find.byType(CustomScrollView), const Offset(0, 250));
        await tester.pump();
        sample(step);
      }
    },
  );
}
