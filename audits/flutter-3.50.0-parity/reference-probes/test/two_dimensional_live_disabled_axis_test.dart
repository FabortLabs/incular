import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final disabledAxes in [
    const <Axis>[],
    const [Axis.horizontal],
    const [Axis.vertical],
    Axis.values,
  ]) {
    for (final timed in [false, true]) {
      testWidgets(
        'A free pan when ${disabledAxes.isEmpty ? 'none' : disabledAxes.map((axis) => axis.name).join('+')} changes policy mid-contact (timed: $timed)',
        (tester) async {
          final horizontal = ScrollController();
          final vertical = ScrollController();
          addTearDown(horizontal.dispose);
          addTearDown(vertical.dispose);
          ScrollPhysics physics(Axis target, bool disabled) =>
              disabled && disabledAxes.contains(target)
              ? const NeverScrollableScrollPhysics(
                  parent: ClampingScrollPhysics(),
                )
              : const ClampingScrollPhysics();
          Future<void> build(bool disabled) => tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: TwoDimensionalScrollable(
                diagonalDragBehavior: DiagonalDragBehavior.free,
                horizontalDetails: ScrollableDetails.horizontal(
                  controller: horizontal,
                  physics: physics(Axis.horizontal, disabled),
                ),
                verticalDetails: ScrollableDetails.vertical(
                  controller: vertical,
                  physics: physics(Axis.vertical, disabled),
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
          Object sample() => (
            horizontal.offset,
            vertical.offset,
            horizontal.position.isScrollingNotifier.value,
            vertical.position.isScrollingNotifier.value,
          );
          Duration time(int ms) => Duration(milliseconds: timed ? ms : 0);
          await build(false);
          final drag = await tester.startGesture(const Offset(240, 200));
          await drag.moveBy(const Offset(-25, -25), timeStamp: time(20));
          await tester.pump(const Duration(milliseconds: 20));
          await drag.moveBy(const Offset(-25, -25), timeStamp: time(40));
          await tester.pump(const Duration(milliseconds: 20));
          expect(sample(), (50.0, 50.0, true, true));
          final bool retires =
              disabledAxes.length == 1 && disabledAxes.contains(Axis.vertical);
          final double moved = retires ? 50 : 75;
          await build(true);
          expect(sample(), (50.0, 50.0, !retires, !retires));
          await drag.moveBy(const Offset(-25, -25), timeStamp: time(60));
          await tester.pump(const Duration(milliseconds: 20));
          expect(sample(), (moved, moved, !retires, !retires));
          await drag.cancel(timeStamp: time(80));
          await tester.pump();
          final bool ballistic = timed && !retires;
          expect(sample(), (moved, moved, ballistic, ballistic));

          final fresh = await tester.startGesture(const Offset(240, 200));
          await fresh.moveBy(const Offset(-25, -25));
          await tester.pump(const Duration(milliseconds: 20));
          await fresh.moveBy(const Offset(-25, -25));
          await tester.pump(const Duration(milliseconds: 20));
          final double next = moved + 50;
          expect(sample(), (next, next, true, true));
          await build(false);
          final bool survives = disabledAxes.isEmpty;
          expect(sample(), (next, next, survives, survives));
          await fresh.moveBy(const Offset(-25, -25));
          await tester.pump(const Duration(milliseconds: 20));
          final double finalOffset = next + (survives ? 25 : 0);
          expect(sample(), (finalOffset, finalOffset, survives, survives));
          await fresh.cancel();
        },
      );
    }
  }
}
