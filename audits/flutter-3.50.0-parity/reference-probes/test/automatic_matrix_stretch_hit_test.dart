import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class StretchOnlyBehavior extends ScrollBehavior {
  const StretchOnlyBehavior();

  @override
  Widget buildOverscrollIndicator(
    BuildContext context,
    Widget child,
    ScrollableDetails details,
  ) => StretchingOverscrollIndicator(
    axisDirection: details.direction,
    clipBehavior: Clip.none,
    child: child,
  );
}

void main() {
  for (final view in ['single child', 'sliver', 'grid']) {
    for (final usePaintedPoint in [true, false]) {
      testWidgets(
        '$view matrix stretch routes tap at ${usePaintedPoint ? "painted" : "resting"} point',
        (WidgetTester tester) async {
          expect(ui.ImageFilter.isShaderFilterSupported, isFalse);
          final semantics = tester.ensureSemantics();
          try {
            const button = Key('narrow target');
            var taps = 0;
            Offset? localUp;
            final target = Positioned(
              left: 260,
              top: 50,
              child: Semantics(
                container: true,
                label: 'stretched target',
                child: GestureDetector(
                  key: button,
                  behavior: HitTestBehavior.opaque,
                  onTap: () => taps++,
                  onTapUp: (details) => localUp = details.localPosition,
                  child: const SizedBox(width: 2, height: 25),
                ),
              ),
            );
            final contents = SizedBox(
              width: 800,
              height: 200,
              child: Stack(children: [target]),
            );
            const physics = ClampingScrollPhysics();
            final scroll = switch (view) {
              'single child' => SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                physics: physics,
                clipBehavior: Clip.none,
                child: contents,
              ),
              'sliver' => CustomScrollView(
                scrollDirection: Axis.horizontal,
                physics: physics,
                clipBehavior: Clip.none,
                slivers: [SliverToBoxAdapter(child: contents)],
              ),
              _ => TwoDimensionalScrollable(
                horizontalDetails: const ScrollableDetails.horizontal(
                  physics: physics,
                ),
                verticalDetails: const ScrollableDetails.vertical(
                  physics: physics,
                ),
                viewportBuilder: (_, y, x) => LayoutBuilder(
                  builder: (_, constraints) {
                    x.applyViewportDimension(constraints.maxWidth);
                    y.applyViewportDimension(constraints.maxHeight);
                    x.applyContentDimensions(0, 480);
                    y.applyContentDimensions(0, 0);
                    return Stack(fit: StackFit.expand, children: [target]);
                  },
                ),
              ),
            };
            await tester.pumpWidget(
              MediaQuery(
                data: const MediaQueryData(size: Size(800, 600)),
                child: Directionality(
                  textDirection: TextDirection.ltr,
                  child: ScrollConfiguration(
                    behavior: const StretchOnlyBehavior(),
                    child: Center(
                      child: SizedBox(width: 320, height: 200, child: scroll),
                    ),
                  ),
                ),
              ),
            );

            final rest = tester.getRect(find.byKey(button));
            final finger = await tester.startGesture(const Offset(400, 300));
            await finger.moveBy(const Offset(60, 0));
            await tester.pump(const Duration(milliseconds: 20));
            await finger.moveBy(const Offset(60, 0));
            await tester.pump(const Duration(milliseconds: 20));
            await tester.pump(const Duration(milliseconds: 300));
            await finger.up();
            await tester.pump(const Duration(milliseconds: 1));
            final displaced = tester.getRect(find.byKey(button));
            expect(displaced.left, greaterThan(rest.right + 1));
            final node = tester.getSemantics(
              find.bySemanticsLabel('stretched target'),
            );
            var accessible = node.rect;
            for (SemanticsNode? step = node; step != null; step = step.parent) {
              if (step.transform case final matrix?) {
                accessible = MatrixUtils.transformRect(matrix, accessible);
              }
            }
            final ratio = tester.view.devicePixelRatio;
            expect(accessible.left / ratio, closeTo(displaced.left, 0.001));
            expect(accessible.right / ratio, closeTo(displaced.right, 0.001));
            expect(accessible.top / ratio, closeTo(displaced.top, 0.001));
            expect(accessible.bottom / ratio, closeTo(displaced.bottom, 0.001));
            await tester.tapAt(
              usePaintedPoint ? displaced.center : rest.center,
            );
            expect(taps, usePaintedPoint ? 1 : 0);
            if (usePaintedPoint) {
              expect(localUp!.dx, closeTo(1.0, 0.001));
              expect(localUp!.dy, closeTo(12.5, 0.001));
            } else {
              expect(localUp, isNull);
            }
          } finally {
            semantics.dispose();
          }
        },
        variant: TargetPlatformVariant.only(TargetPlatform.android),
      );
    }
  }
}
