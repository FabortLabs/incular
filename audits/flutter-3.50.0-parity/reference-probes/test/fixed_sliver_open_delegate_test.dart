import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final count in <int?>[null, 42]) {
    testWidgets(
      'A fixed sliver lazily honors a nullable delegate (count=$count)',
      (WidgetTester tester) async {
        final calls = <int>[];
        final controller = ScrollController();
        addTearDown(controller.dispose);
        final sliver = SliverFixedExtentList(
          itemExtent: 100,
          delegate: SliverChildBuilderDelegate((BuildContext context, int i) {
            calls.add(i);
            return i < (count == null ? 12 : 4)
                ? SizedBox(key: ValueKey<int>(i), height: 300)
                : null;
          }, childCount: count),
        );
        expect(calls, isEmpty);
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: CustomScrollView(
              controller: controller,
              slivers: <Widget>[sliver],
            ),
          ),
        );
        expect(tester.getSize(find.byKey(const ValueKey<int>(0))).height, 100);
        if (count == null) {
          expect(calls, List<int>.generate(9, (int i) => i));
          expect(controller.position.maxScrollExtent, double.infinity);
          controller.jumpTo(600);
          await tester.pumpAndSettle();
          expect(controller.position.maxScrollExtent, 600);
          expect(calls, List<int>.generate(13, (int i) => i));
        } else {
          expect(controller.position.maxScrollExtent, 0);
          expect(calls, <int>[0, 1, 2, 3, 4]);
        }
      },
    );
  }
}
