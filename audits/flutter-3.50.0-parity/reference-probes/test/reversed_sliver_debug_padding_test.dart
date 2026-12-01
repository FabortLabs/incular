import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'reversed sliver padding uses the outside and child paint rectangles',
    (tester) async {
      for (final axis in [Axis.vertical, Axis.horizontal]) {
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: CustomScrollView(
              scrollDirection: axis,
              reverse: true,
              slivers: const [
                SliverPadding(
                  padding: EdgeInsets.fromLTRB(12, 10, 24, 30),
                  sliver: SliverToBoxAdapter(
                    child: SizedBox.square(dimension: 40),
                  ),
                ),
              ],
            ),
          ),
        );
        final padding = tester.renderObject<RenderSliverPadding>(
          find.byType(SliverPadding),
        );
        final outer = padding.parentData! as SliverPhysicalParentData;
        final inside = padding.child!.parentData! as SliverPhysicalParentData;
        if (axis == Axis.vertical) {
          expect(outer.paintOffset, const Offset(0, 520));
          expect(inside.paintOffset, const Offset(12, 10));
          expect(padding.geometry!.paintExtent, 80);
          expect(padding.child!.constraints.crossAxisExtent, 764);
        } else {
          expect(outer.paintOffset, const Offset(724, 0));
          expect(inside.paintOffset, const Offset(12, 10));
          expect(padding.geometry!.paintExtent, 76);
          expect(padding.child!.constraints.crossAxisExtent, 560);
        }
        expect(padding.child!.geometry!.paintExtent, 40);
        debugPaintSizeEnabled = true;
        try {
          padding.markNeedsPaint();
          await tester.pump();
          expect(tester.takeException(), isNull);
        } finally {
          debugPaintSizeEnabled = false;
        }
      }
    },
  );

  testWidgets('partly scrolled sliver has only its remaining leading padding', (
    tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: CustomScrollView(
          controller: controller,
          slivers: const [
            SliverPadding(
              padding: EdgeInsets.fromLTRB(12, 10, 24, 30),
              sliver: SliverToBoxAdapter(child: SizedBox(height: 1000)),
            ),
          ],
        ),
      ),
    );
    final padding = tester.renderObject<RenderSliverPadding>(
      find.byType(SliverPadding),
    );
    final childPlacement =
        padding.child!.parentData! as SliverPhysicalParentData;
    expect(childPlacement.paintOffset, const Offset(12, 10));
    controller.jumpTo(6);
    await tester.pump();
    expect(childPlacement.paintOffset, const Offset(12, 4));
    controller.jumpTo(11);
    await tester.pump();
    expect(childPlacement.paintOffset, const Offset(12, 0));
  });
}
