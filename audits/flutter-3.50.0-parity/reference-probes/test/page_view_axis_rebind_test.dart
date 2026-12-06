import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final double fraction in [.75, 1.25]) {
    testWidgets(
      'PageView rebases the fractional position on an axis change ($fraction)',
      (tester) async {
        final controller = PageController(viewportFraction: fraction);
        addTearDown(controller.dispose);
        final changes = <int>[];
        final box = GlobalKey();
        final page = GlobalKey();
        final children = List.generate(
          6,
          (i) => SizedBox.expand(key: i == 2 ? page : ValueKey(i)),
        );
        Future<void> mount(Axis axis) => tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: Align(
              alignment: Alignment.topLeft,
              child: SizedBox(
                key: box,
                width: 200,
                height: 120,
                child: PageView(
                  controller: controller,
                  scrollDirection: axis,
                  pageSnapping: false,
                  onPageChanged: changes.add,
                  children: children,
                ),
              ),
            ),
          ),
        );
        double pixels(double viewport) =>
            viewport * fraction * 1.6 +
            (fraction > 1 ? (fraction - 1) * viewport / 2 : 0);
        await mount(Axis.horizontal);
        controller.jumpTo(pixels(200));
        await tester.pump();
        expect(controller.page, closeTo(1.6, 0.00001));
        final Element retained = tester.element(find.byKey(page));
        for (final (
              Axis axis,
              double extent,
              double expectedPage,
              double expectedPixels,
            )
            in [
              (Axis.horizontal, 200.0, 1.6, pixels(200)),
              (
                Axis.vertical,
                120.0,
                fraction < 1 ? 1.6 : 1.64,
                fraction < 1 ? 144.0 : 261.0,
              ),
              (
                Axis.horizontal,
                200.0,
                fraction < 1 ? 1.6 : 1.5733333333333333,
                fraction < 1 ? 240.0 : 418.3333333333333,
              ),
            ]) {
          await mount(axis);
          expect(controller.page, closeTo(expectedPage, 0.00001));
          expect(controller.offset, closeTo(expectedPixels, 0.00001));
          expect(tester.element(find.byKey(page)), same(retained));
          final Offset local =
              tester.getTopLeft(find.byKey(page)) -
              tester.getTopLeft(find.byKey(box));
          final double leading =
              ((fraction < 1 ? 1 - fraction : 0) * extent / 2) +
              2 * extent * fraction -
              expectedPixels;
          expect(
            axis == Axis.horizontal ? local.dx : local.dy,
            closeTo(leading, 0.00001),
          );
          expect(axis == Axis.horizontal ? local.dy : local.dx, 0);
        }
        expect(changes, [2]);
      },
    );
  }
}
