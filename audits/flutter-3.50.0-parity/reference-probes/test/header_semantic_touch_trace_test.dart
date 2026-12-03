import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final resizing in [false, true]) {
    testWidgets(
      'physical header scroll and tagged parent: resizing $resizing',
      (tester) async {
        final handle = tester.ensureSemantics();
        final controller = ScrollController();
        addTearDown(controller.dispose);
        try {
          final label = resizing ? 'header' : 'PinnedHeaderSliver';
          final view = CustomScrollView(
            controller: controller,
            slivers: [
              const SliverToBoxAdapter(
                child: SizedBox(height: 100, child: Text('First child')),
              ),
              if (resizing)
                SliverResizingHeader(
                  minExtentPrototype: const SizedBox(height: 300),
                  child: SizedBox(height: 300, child: Text(label)),
                )
              else
                PinnedHeaderSliver(child: Text(label)),
              SliverList.builder(
                itemCount: 50,
                itemBuilder: (_, i) => Text('Item $i'),
              ),
            ],
          );
          await tester.pumpWidget(
            Directionality(textDirection: TextDirection.ltr, child: view),
          );
          expect(tester.getTopLeft(find.text('First child')).dy, 0);
          expect(tester.getSize(find.text('First child')).height, 100);
          final nodeId = tester.getSemantics(find.text(label)).id;
          final exclude = RenderViewport.excludeFromScrolling;
          final pane = RenderViewport.useTwoPaneSemantics;

          void check(double pixels, double y, bool pinned) {
            expect(controller.offset, pixels);
            final finder = find.text(label);
            final bounds = tester.getRect(finder);
            expect(bounds.top, y);
            if (resizing) {
              expect(bounds, Rect.fromLTWH(0, y, 800, 300));
            }
            final node = tester.getSemantics(finder);
            expect(node.id, nodeId);
            expect(node.tags?.contains(exclude) ?? false, isFalse);
            expect(node.parent?.tags?.contains(exclude) ?? false, pinned);
            if (pinned) {
              expect(node.parent!.tags, {exclude, pane});
            }
          }

          check(0, 100, false);
          for (final distance in [100.0, resizing ? 300.0 : 20.0]) {
            await tester.drag(
              find.byType(CustomScrollView),
              Offset(0, -distance),
            );
            await tester.pumpAndSettle();
            check(distance == 100 ? 100 : 100 + distance, 0, distance != 100);
          }
        } finally {
          handle.dispose();
        }
      },
    );
  }
}
