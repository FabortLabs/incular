import 'dart:math' as math;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final (before, after) in [
    (DiagonalDragBehavior.free, DiagonalDragBehavior.none),
    (DiagonalDragBehavior.none, DiagonalDragBehavior.free),
    (
      DiagonalDragBehavior.weightedEvent,
      DiagonalDragBehavior.weightedContinuous,
    ),
    (DiagonalDragBehavior.weightedEvent, DiagonalDragBehavior.free),
    (DiagonalDragBehavior.free, DiagonalDragBehavior.weightedContinuous),
  ]) {
    for (final drainMotion in [false, true]) {
      testWidgets(
        '${before.name} to ${after.name} during a pan (more motion: $drainMotion)',
        (tester) async {
          final horizontal = ScrollController();
          final vertical = ScrollController();
          addTearDown(horizontal.dispose);
          addTearDown(vertical.dispose);
          Future<void> build(DiagonalDragBehavior mode) => tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: TwoDimensionalScrollable(
                diagonalDragBehavior: mode,
                horizontalDetails: ScrollableDetails.horizontal(
                  controller: horizontal,
                  physics: const ClampingScrollPhysics(),
                ),
                verticalDetails: ScrollableDetails.vertical(
                  controller: vertical,
                  physics: const ClampingScrollPhysics(),
                ),
                viewportBuilder: (context, v, h) => LayoutBuilder(
                  builder: (context, limits) {
                    h.applyViewportDimension(limits.maxWidth);
                    v.applyViewportDimension(limits.maxHeight);
                    h.applyContentDimensions(0, 600);
                    v.applyContentDimensions(0, 600);
                    return const SizedBox.expand();
                  },
                ),
              ),
            ),
          );
          Object samples() => (
            horizontal.offset,
            vertical.offset,
            horizontal.position.isScrollingNotifier.value,
            vertical.position.isScrollingNotifier.value,
          );
          await build(before);
          final old = await tester.startGesture(const Offset(240, 200));
          Future<void> sample(TestGesture gesture, int ms) async {
            await gesture.moveBy(
              const Offset(-30, -12),
              timeStamp: Duration(milliseconds: ms),
            );
            await tester.pump(const Duration(milliseconds: 20));
          }

          await sample(old, 20);
          await sample(old, 40);
          final initial = switch (before) {
            DiagonalDragBehavior.none => (30.0, 0.0, true, false),
            DiagonalDragBehavior.free => (60.0, 24.0, true, true),
            _ => (60.0, 0.0, true, true),
          };
          expect(samples(), initial);
          await build(after);
          expect(samples(), initial);
          var expected = initial;
          if (drainMotion) {
            if (before != DiagonalDragBehavior.none &&
                after != DiagonalDragBehavior.none) {
              await old.moveBy(
                const Offset(-5, -110),
                timeStamp: const Duration(milliseconds: 60),
              );
              await tester.pump(const Duration(milliseconds: 20));
            } else {
              await sample(old, 60);
            }
            expected = switch ((before, after)) {
              (_, DiagonalDragBehavior.none) => (60.0, 36.0, true, true),
              (DiagonalDragBehavior.none, _) => (60.0, 0.0, true, false),
              (_, DiagonalDragBehavior.free) => (65.0, 110.0, true, true),
              _ => (initial.$1, initial.$2 + 110, true, true),
            };
            expect(samples(), expected);
          }
          await old.up(
            timeStamp: Duration(milliseconds: drainMotion ? 80 : 60),
          );
          await tester.pump(const Duration(milliseconds: 80));
          expect(samples(), expected);
          await tester.pumpAndSettle();

          final fresh = await tester.startGesture(const Offset(240, 200));
          final exception = tester.takeException();
          if (before == DiagonalDragBehavior.none) {
            expect(exception.toString(), contains('_hold == null'));
          } else {
            expect(exception, isNull);
          }
          final oldPixels = (horizontal.offset, vertical.offset);
          await sample(fresh, 20);
          await sample(fresh, 40);
          final (horizontalDelta, verticalDelta) = switch ((before, after)) {
            (_, DiagonalDragBehavior.none) => (0.0, 24.0),
            (DiagonalDragBehavior.none, _) => (30.0, 0.0),
            (_, DiagonalDragBehavior.free) => (60.0, 24.0),
            _ => (60.0, 0.0),
          };
          expect(
            horizontal.offset - oldPixels.$1,
            closeTo(
              math.min(
                horizontalDelta,
                horizontal.position.maxScrollExtent - oldPixels.$1,
              ),
              .00001,
            ),
          );
          expect(
            vertical.offset - oldPixels.$2,
            closeTo(
              math.min(
                verticalDelta,
                vertical.position.maxScrollExtent - oldPixels.$2,
              ),
              .00001,
            ),
          );
          await fresh.cancel();
        },
      );
    }
  }
}
