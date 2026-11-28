import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'varied extents remeasure with live scroll and viewport dimensions',
    (tester) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);
      addTearDown(tester.view.reset);
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(200, 120);

      SliverLayoutDimensions? latest;
      Widget build(double header) => Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          controller: controller,
          slivers: [
            SliverToBoxAdapter(child: SizedBox(height: header)),
            SliverVariedExtentList.builder(
              itemCount: 30,
              itemExtentBuilder: (index, dimensions) {
                latest = dimensions;
                return dimensions.crossAxisExtent / 10 +
                    dimensions.scrollOffset / 4 +
                    dimensions.precedingScrollExtent / 10;
              },
              itemBuilder: (context, index) =>
                  SizedBox(key: ValueKey(index), height: 1),
            ),
          ],
        ),
      );
      await tester.pumpWidget(build(50));

      void verify(SliverLayoutDimensions dimensions, Rect expected) {
        expect(latest, dimensions);
        expect(
          tester.getRect(find.byKey(const ValueKey(1), skipOffstage: false)),
          expected,
        );
      }

      verify(
        const SliverLayoutDimensions(
          scrollOffset: 0,
          precedingScrollExtent: 50,
          viewportMainAxisExtent: 120,
          crossAxisExtent: 200,
        ),
        const Rect.fromLTWH(0, 75, 200, 25),
      );

      controller.jumpTo(100);
      await tester.pump();
      verify(
        const SliverLayoutDimensions(
          scrollOffset: 50,
          precedingScrollExtent: 50,
          viewportMainAxisExtent: 120,
          crossAxisExtent: 200,
        ),
        const Rect.fromLTWH(0, -12.5, 200, 37.5),
      );

      tester.view.physicalSize = const Size(300, 180);
      await tester.pump();
      verify(
        const SliverLayoutDimensions(
          scrollOffset: 50,
          precedingScrollExtent: 50,
          viewportMainAxisExtent: 180,
          crossAxisExtent: 300,
        ),
        const Rect.fromLTWH(0, -2.5, 300, 47.5),
      );

      await tester.pumpWidget(build(80));
      verify(
        const SliverLayoutDimensions(
          scrollOffset: 20,
          precedingScrollExtent: 80,
          viewportMainAxisExtent: 180,
          crossAxisExtent: 300,
        ),
        const Rect.fromLTWH(0, 23, 300, 43),
      );
    },
  );
}
