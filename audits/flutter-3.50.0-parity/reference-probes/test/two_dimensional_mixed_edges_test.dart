import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class MixedEdgeBehavior extends ScrollBehavior {
  const MixedEdgeBehavior(this.horizontalGlows);

  final bool horizontalGlows;

  @override
  Widget buildOverscrollIndicator(
    BuildContext context,
    Widget child,
    ScrollableDetails details,
  ) {
    final horizontal =
        axisDirectionToAxis(details.direction) == Axis.horizontal;
    if (horizontal == horizontalGlows) {
      return GlowingOverscrollIndicator(
        axisDirection: details.direction,
        color: const Color(0xffffffff),
        child: child,
      );
    }
    return StretchingOverscrollIndicator(
      axisDirection: details.direction,
      clipBehavior: Clip.none,
      child: child,
    );
  }
}

void main() {
  for (final horizontalGlows in [true, false]) {
    testWidgets(
      'mixed grid edges preserve axis order, horizontal glow=$horizontalGlows',
      (WidgetTester tester) async {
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
                behavior: MixedEdgeBehavior(horizontalGlows),
                child: Center(
                  child: SizedBox(
                    width: 320,
                    height: 260,
                    child: TwoDimensionalScrollable(
                      diagonalDragBehavior: DiagonalDragBehavior.free,
                      horizontalDetails: ScrollableDetails.horizontal(
                        controller: horizontal,
                      ),
                      verticalDetails: ScrollableDetails.vertical(
                        controller: vertical,
                      ),
                      viewportBuilder: (_, y, x) => LayoutBuilder(
                        builder: (_, constraints) {
                          x.applyViewportDimension(constraints.maxWidth);
                          y.applyViewportDimension(constraints.maxHeight);
                          x.applyContentDimensions(0, 500);
                          y.applyContentDimensions(0, 500);
                          return const ColoredBox(
                            color: Color(0xff000000),
                            child: SizedBox.expand(),
                          );
                        },
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );

        final touch = await tester.startGesture(const Offset(400, 300));
        await touch.moveBy(const Offset(40, 40));
        await tester.pump(const Duration(milliseconds: 20));
        await touch.moveBy(const Offset(40, 40));
        await tester.pump(const Duration(milliseconds: 20));
        await tester.pump(const Duration(milliseconds: 50));
        final glow = find.byType(GlowingOverscrollIndicator);
        final stretch = find.byType(StretchEffect);
        expect(
          tester.widget<StretchEffect>(stretch).axis,
          horizontalGlows ? Axis.vertical : Axis.horizontal,
        );
        expect(
          tester.widget<StretchEffect>(stretch).stretchStrength,
          isNonZero,
        );
        expect(
          find.ancestor(of: glow, matching: stretch),
          horizontalGlows ? findsOneWidget : findsNothing,
        );
        expect((horizontal.offset, vertical.offset), (0.0, 0.0));
        await touch.up();
        await tester.pumpAndSettle();
      },
      variant: TargetPlatformVariant.only(TargetPlatform.android),
    );
  }
}
