import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _BouncingBehavior extends ScrollBehavior {
  const _BouncingBehavior();

  @override
  ScrollPhysics getScrollPhysics(BuildContext context) =>
      const BouncingScrollPhysics();
}

void main() {
  testWidgets('one explicit grid axis leaves the other on ambient physics', (
    WidgetTester tester,
  ) async {
    final horizontal = ScrollController();
    final vertical = ScrollController();
    addTearDown(horizontal.dispose);
    addTearDown(vertical.dispose);

    await tester.pumpWidget(
      MediaQuery(
        data: const MediaQueryData(size: Size(800, 600)),
        child: Directionality(
          textDirection: TextDirection.ltr,
          child: ScrollConfiguration(
            behavior: const _BouncingBehavior(),
            child: TwoDimensionalScrollable(
              horizontalDetails: ScrollableDetails.horizontal(
                controller: horizontal,
                physics: const ClampingScrollPhysics(),
              ),
              verticalDetails: ScrollableDetails.vertical(controller: vertical),
              viewportBuilder: (context, verticalOffset, horizontalOffset) =>
                  LayoutBuilder(
                    builder: (context, constraints) {
                      horizontalOffset.applyViewportDimension(
                        constraints.maxWidth,
                      );
                      verticalOffset.applyViewportDimension(
                        constraints.maxHeight,
                      );
                      horizontalOffset.applyContentDimensions(0, 400);
                      verticalOffset.applyContentDimensions(0, 600);
                      return const SizedBox.expand();
                    },
                  ),
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    for (final outward in [const Offset(1, 0), const Offset(0, 1)]) {
      final gesture = await tester.startGesture(const Offset(100, 100));
      for (var i = 0; i < 3; i++) {
        await gesture.moveBy(outward * 30);
        await tester.pump(const Duration(milliseconds: 16));
      }
      expect(horizontal.offset, 0);
      if (outward.dx == 1) {
        expect(vertical.offset, 0);
      } else {
        expect(vertical.offset, closeTo(-44.079, 0.001));
      }
      await gesture.up();
      await tester.pumpAndSettle();
      expect((horizontal.offset, vertical.offset), (0.0, 0.0));
    }
  });
}
