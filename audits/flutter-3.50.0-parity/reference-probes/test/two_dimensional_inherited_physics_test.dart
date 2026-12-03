import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _NeverBehavior extends ScrollBehavior {
  const _NeverBehavior();

  @override
  ScrollPhysics getScrollPhysics(BuildContext context) =>
      const NeverScrollableScrollPhysics();
}

void main() {
  testWidgets(
    'the two grid axes inherit or override the surrounding input policy',
    (WidgetTester tester) async {
      final horizontal = ScrollController();
      final vertical = ScrollController();
      addTearDown(horizontal.dispose);
      addTearDown(vertical.dispose);

      Future<void> build({
        required ScrollBehavior behavior,
        ScrollPhysics? horizontalPhysics,
      }) async {
        await tester.pumpWidget(
          MediaQuery(
            data: const MediaQueryData(size: Size(800, 600)),
            child: Directionality(
              textDirection: TextDirection.ltr,
              child: ScrollConfiguration(
                behavior: behavior,
                child: TwoDimensionalScrollable(
                  horizontalDetails: ScrollableDetails.horizontal(
                    controller: horizontal,
                    physics: horizontalPhysics,
                  ),
                  verticalDetails: ScrollableDetails.vertical(
                    controller: vertical,
                  ),
                  viewportBuilder: (context, verticalOffset, horizontalOffset) {
                    return LayoutBuilder(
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
                    );
                  },
                ),
              ),
            ),
          ),
        );
        await tester.pump();
      }

      Future<void> wheel(double x, double y) async {
        await tester.sendEventToBinding(
          PointerScrollEvent(
            position: const Offset(100, 100),
            kind: PointerDeviceKind.mouse,
            scrollDelta: Offset(x, y),
          ),
        );
        await tester.pump();
      }

      await build(behavior: const _NeverBehavior());
      await wheel(60, 0);
      await wheel(0, 35);
      expect((horizontal.offset, vertical.offset), (0.0, 0.0));
      vertical.jumpTo(10);
      await tester.pump();
      expect(vertical.offset, 10);

      await build(
        behavior: const _NeverBehavior(),
        horizontalPhysics: const AlwaysScrollableScrollPhysics(),
      );
      await wheel(60, 0);
      await wheel(0, 35);
      expect((horizontal.offset, vertical.offset), (60.0, 10.0));

      await build(behavior: const ScrollBehavior());
      await wheel(0, 35);
      expect((horizontal.offset, vertical.offset), (60.0, 45.0));
    },
  );
}
