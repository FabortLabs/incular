import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('whole-page slivers follow the actual pointer drag offsets', (
    WidgetTester tester,
  ) async {
    final position = ScrollController();
    addTearDown(position.dispose);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          controller: position,
          slivers: [
            SliverFillViewport(
              delegate: SliverChildListDelegate(
                [
                  for (var page = 0; page < 20; page++)
                    ColoredBox(
                      color: const Color(0xFF00FF00),
                      child: Text('$page'),
                    ),
                ],
                addAutomaticKeepAlives: false,
                addSemanticIndexes: false,
              ),
            ),
          ],
        ),
      ),
    );

    void check(double offset, List<int> visible) {
      expect(position.offset, offset);
      for (var page = 0; page < 5; page++) {
        final finder = find.text('$page');
        expect(finder, visible.contains(page) ? findsOneWidget : findsNothing);
        if (visible.contains(page)) {
          expect(tester.getSize(finder), const Size(800, 600));
          expect(tester.getTopLeft(finder), Offset(0, 600 * page - offset));
        }
      }
    }

    check(0, [0]);
    for (final (dy, offset, visible) in [
      (-700.0, 700.0, [1, 2]),
      (200.0, 500.0, [0, 1]),
      (700.0, 0.0, [0]),
    ]) {
      await tester.drag(find.byType(Scrollable), Offset(0, dy));
      await tester.pump();
      check(offset, visible);
    }
  });
}
