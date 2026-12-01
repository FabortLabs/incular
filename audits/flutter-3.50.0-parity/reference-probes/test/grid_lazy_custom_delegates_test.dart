import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const layout = SliverGridDelegateWithFixedCrossAxisCount(
    crossAxisCount: 1,
    mainAxisExtent: 100,
  );
  for (final direct in <bool>[false, true]) {
    for (final count in <int?>[null, 42]) {
      testWidgets(
        'Custom grid child delegate is lazy: sliver=$direct count=$count',
        (WidgetTester tester) async {
          final calls = <int>[];
          final controller = ScrollController();
          addTearDown(controller.dispose);
          final children = SliverChildBuilderDelegate((
            BuildContext context,
            int i,
          ) {
            calls.add(i);
            return i < (count == null ? 12 : 4)
                ? SizedBox(key: ValueKey<int>(i), height: 300)
                : null;
          }, childCount: count);
          final Widget view;
          if (direct) {
            view = CustomScrollView(
              controller: controller,
              slivers: <Widget>[
                SliverGrid(delegate: children, gridDelegate: layout),
              ],
            );
          } else {
            view = GridView.custom(
              controller: controller,
              gridDelegate: layout,
              childrenDelegate: children,
            );
          }
          expect(calls, isEmpty);
          await tester.pumpWidget(
            Directionality(textDirection: TextDirection.ltr, child: view),
          );
          expect(
            tester.getSize(find.byKey(const ValueKey<int>(0))).height,
            100,
          );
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

  for (final direct in <bool>[false, true]) {
    testWidgets(
      'A child delegate retains a key across grid rows: sliver=$direct',
      (WidgetTester tester) async {
        const layout = SliverGridDelegateWithFixedCrossAxisCount(
          crossAxisCount: 2,
          mainAxisExtent: 100,
        );
        int lookups = 0;
        Widget build(List<int> ids) {
          final children = SliverChildBuilderDelegate(
            (BuildContext context, int i) =>
                SizedBox(key: ValueKey<int>(ids[i]), height: 100),
            childCount: ids.length,
            findChildIndexCallback: (Key key) {
              lookups += 1;
              final int index = ids.indexOf((key as ValueKey<int>).value);
              return index < 0 ? null : index;
            },
          );
          final Widget view;
          if (direct) {
            view = CustomScrollView(
              slivers: <Widget>[
                SliverGrid(delegate: children, gridDelegate: layout),
              ],
            );
          } else {
            view = GridView.custom(
              gridDelegate: layout,
              childrenDelegate: children,
            );
          }
          return Directionality(textDirection: TextDirection.ltr, child: view);
        }

        final target = find.byKey(const ValueKey<int>(1));
        await tester.pumpWidget(build(<int>[1, 2, 3, 4]));
        final retained = tester.element(target);
        expect(tester.getTopLeft(target), Offset.zero);
        expect(lookups, 0);
        await tester.pumpWidget(build(<int>[4, 2, 3, 1]));
        expect(lookups, greaterThan(0));
        expect(tester.element(target), same(retained));
        expect(tester.getTopLeft(target), const Offset(400, 100));
      },
    );
  }
}
