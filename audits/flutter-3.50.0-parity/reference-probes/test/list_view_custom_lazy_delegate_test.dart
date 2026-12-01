import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final count in <int?>[null, 42]) {
    testWidgets('ListView.custom defers its nullable builder, count=$count', (
      WidgetTester tester,
    ) async {
      final calls = <int>[];
      final controller = ScrollController();
      addTearDown(controller.dispose);
      final list = ListView.custom(
        controller: controller,
        childrenDelegate: SliverChildBuilderDelegate((
          BuildContext context,
          int i,
        ) {
          calls.add(i);
          final int limit = count == null ? 12 : 4;
          return i < limit ? const SizedBox(height: 100) : null;
        }, childCount: count),
      );
      expect(calls, isEmpty);
      await tester.pumpWidget(
        Directionality(textDirection: TextDirection.ltr, child: list),
      );
      if (count == null) {
        expect(calls, List<int>.generate(9, (int i) => i));
        expect(controller.position.maxScrollExtent, double.infinity);
        controller.jumpTo(600);
        await tester.pumpAndSettle();
        expect(calls, List<int>.generate(13, (int i) => i));
        expect(controller.position.maxScrollExtent, 600);
      } else {
        expect(calls, <int>[0, 1, 2, 3, 4]);
        expect(controller.position.maxScrollExtent, 0);
      }
    });
  }

  testWidgets(
    'ListView.custom consults the delegate when a retained key moves',
    (WidgetTester tester) async {
      int lookups = 0;
      Widget build(List<int> ids) => Directionality(
        textDirection: TextDirection.ltr,
        child: ListView.custom(
          childrenDelegate: SliverChildBuilderDelegate(
            (BuildContext context, int i) =>
                SizedBox(key: ValueKey<int>(ids[i]), height: 100),
            childCount: ids.length,
            findChildIndexCallback: (Key key) {
              lookups += 1;
              final int i = ids.indexOf((key as ValueKey<int>).value);
              return i < 0 ? null : i;
            },
          ),
        ),
      );

      final tile = find.byKey(const ValueKey<int>(1));
      await tester.pumpWidget(build(<int>[1, 2, 3]));
      final retained = tester.element(tile);
      expect(tester.getTopLeft(tile).dy, 0);
      expect(lookups, 0);
      await tester.pumpWidget(build(<int>[2, 1, 3]));
      expect(lookups, greaterThan(0));
      expect(tester.element(tile), same(retained));
      expect(tester.getTopLeft(tile).dy, 100);
    },
  );
}
