import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final count in <int?>[null, 42]) {
    testWidgets('PageView.custom defers nullable pages, count=$count', (
      WidgetTester tester,
    ) async {
      final calls = <int>[];
      final controller = PageController(viewportFraction: 0.25);
      addTearDown(controller.dispose);
      final view = PageView.custom(
        scrollDirection: Axis.vertical,
        padEnds: false,
        controller: controller,
        childrenDelegate: SliverChildBuilderDelegate((
          BuildContext context,
          int i,
        ) {
          calls.add(i);
          return i < (count == null ? 6 : 3)
              ? SizedBox(key: ValueKey<int>(i), height: 300)
              : null;
        }, childCount: count),
      );
      expect(calls, isEmpty);
      await tester.pumpWidget(
        Directionality(textDirection: TextDirection.ltr, child: view),
      );
      expect(tester.getSize(find.byKey(const ValueKey<int>(0))).height, 150);
      if (count == null) {
        expect(calls, <int>[0, 1, 2, 3]);
        expect(controller.position.maxScrollExtent, double.infinity);
        controller.jumpTo(450);
        await tester.pumpAndSettle();
        expect(calls, <int>[0, 1, 2, 3, 4, 5, 6, 2]);
        // After the correction the next layout no longer requests the
        // null slot, so the pinned Flutter baseline reports unknown again.
        expect(controller.position.maxScrollExtent, double.infinity);
        expect(controller.position.pixels, 300);
      } else {
        expect(calls, <int>[0, 1, 2, 3]);
        expect(controller.position.maxScrollExtent, 0);
      }
    });
  }
}
