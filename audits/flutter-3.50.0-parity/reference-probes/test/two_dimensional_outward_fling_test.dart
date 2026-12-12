import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final axis in Axis.values) {
    for (final held in [false, true]) {
      testWidgets(
        '${axis.name} outward pull with ${held ? "held" : "fast"} release',
        (WidgetTester tester) async {
          final horizontal = ScrollController();
          final vertical = ScrollController();
          addTearDown(horizontal.dispose);
          addTearDown(vertical.dispose);

          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: Center(
                child: SizedBox(
                  width: 320,
                  height: 260,
                  child: TwoDimensionalScrollable(
                    horizontalDetails: ScrollableDetails.horizontal(
                      controller: horizontal,
                      physics: const ClampingScrollPhysics(),
                    ),
                    verticalDetails: ScrollableDetails.vertical(
                      controller: vertical,
                      physics: const ClampingScrollPhysics(),
                    ),
                    viewportBuilder: (_, y, x) => LayoutBuilder(
                      builder: (_, constraints) {
                        x.applyViewportDimension(constraints.maxWidth);
                        y.applyViewportDimension(constraints.maxHeight);
                        x.applyContentDimensions(0, 500);
                        y.applyContentDimensions(0, 500);
                        return const SizedBox.expand();
                      },
                    ),
                  ),
                ),
              ),
            ),
          );
          final delta = axis == Axis.horizontal
              ? const Offset(40, 0)
              : const Offset(0, 40);
          final contact = await tester.createGesture();
          await contact.down(
            const Offset(400, 300),
            timeStamp: const Duration(milliseconds: 1),
          );
          await contact.moveBy(
            delta,
            timeStamp: const Duration(milliseconds: 2),
          );
          await tester.pump(const Duration(milliseconds: 20));
          await contact.moveBy(
            delta,
            timeStamp: const Duration(milliseconds: 21),
          );
          await tester.pump(const Duration(milliseconds: 20));
          expect((horizontal.offset, vertical.offset), (0.0, 0.0));
          if (held) {
            await tester.pump(const Duration(milliseconds: 300));
            await contact.moveBy(
              Offset.zero,
              timeStamp: const Duration(milliseconds: 341),
            );
            await tester.pump(const Duration(milliseconds: 60));
          }
          await contact.up(timeStamp: Duration(milliseconds: held ? 401 : 41));
          const inwardTrace = [
            0.0,
            158.97530746221952,
            315.9058767571963,
            470.79871037699644,
          ];
          // The rapid sample sequence yields an inward terminal estimate even
          // though both pointer moves were outward. Holding cancels that fling.
          for (var frame = 0; frame < 25; frame++) {
            await tester.pump(const Duration(milliseconds: 20));
            final moving = axis == Axis.horizontal
                ? horizontal.offset
                : vertical.offset;
            final stationary = axis == Axis.horizontal
                ? vertical.offset
                : horizontal.offset;
            final expected = held
                ? 0.0
                : (frame < inwardTrace.length ? inwardTrace[frame] : 500.0);
            expect(moving, closeTo(expected, 0.000001), reason: 'frame $frame');
            expect(stationary, 0.0);
          }
          expect(horizontal.position.isScrollingNotifier.value, isFalse);
          expect(vertical.position.isScrollingNotifier.value, isFalse);
        },
        variant: TargetPlatformVariant.only(TargetPlatform.android),
      );
    }
  }
}
