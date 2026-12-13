import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final mode in [DiagonalDragBehavior.none, DiagonalDragBehavior.free]) {
    testWidgets(
      'A held ${mode.name} grid contact sees both ranges disappear and regrow',
      (tester) async {
        final horizontal = ScrollController();
        final vertical = ScrollController();
        addTearDown(horizontal.dispose);
        addTearDown(vertical.dispose);
        Future<void> build(double max) => tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: TwoDimensionalScrollable(
              diagonalDragBehavior: mode,
              dragStartBehavior: DragStartBehavior.down,
              horizontalDetails: ScrollableDetails.horizontal(
                controller: horizontal,
                physics: const ClampingScrollPhysics(),
              ),
              verticalDetails: ScrollableDetails.vertical(
                controller: vertical,
                physics: const ClampingScrollPhysics(),
              ),
              viewportBuilder: (_, v, h) => LayoutBuilder(
                builder: (_, limits) {
                  h.applyViewportDimension(limits.maxWidth);
                  v.applyViewportDimension(limits.maxHeight);
                  if (!h.applyContentDimensions(0, max)) {
                    h.applyContentDimensions(0, max);
                  }
                  if (!v.applyContentDimensions(0, max)) {
                    v.applyContentDimensions(0, max);
                  }
                  return const SizedBox.expand();
                },
              ),
            ),
          ),
        );
        (double, double) offsets() => (horizontal.offset, vertical.offset);
        await build(600);
        final hold = await tester.startGesture(const Offset(240, 200));
        expect(offsets(), (0.0, 0.0));
        await build(0);
        expect(offsets(), (0.0, 0.0));
        await build(600);
        await hold.moveBy(
          const Offset(-32, -8),
          timeStamp: const Duration(milliseconds: 70),
        );
        await tester.pump();
        expect(offsets(), (0.0, 0.0));
        await hold.up(timeStamp: const Duration(milliseconds: 200));
        await tester.pumpAndSettle();
        final fresh = await tester.startGesture(const Offset(240, 200));
        await fresh.moveBy(
          const Offset(-32, -8),
          timeStamp: const Duration(milliseconds: 20),
        );
        await tester.pump();
        expect(
          offsets(),
          mode == DiagonalDragBehavior.none ? (32.0, 0.0) : (32.0, 8.0),
        );
        await fresh.up(timeStamp: const Duration(milliseconds: 200));
        await tester.pumpAndSettle();
      },
    );
  }
}
