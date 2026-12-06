import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Grid extends TwoDimensionalScrollView {
  const _Grid({required super.delegate, required super.verticalDetails});

  @override
  Widget buildViewport(
    BuildContext context,
    ViewportOffset vertical,
    ViewportOffset horizontal,
  ) {
    return _Viewport(
      horizontalOffset: horizontal,
      horizontalAxisDirection: AxisDirection.right,
      verticalOffset: vertical,
      verticalAxisDirection: AxisDirection.down,
      delegate: delegate,
      mainAxis: Axis.vertical,
    );
  }
}

class _Viewport extends TwoDimensionalViewport {
  const _Viewport({
    required super.horizontalOffset,
    required super.horizontalAxisDirection,
    required super.verticalOffset,
    required super.verticalAxisDirection,
    required super.delegate,
    required super.mainAxis,
  });

  @override
  _RenderViewport createRenderObject(BuildContext context) => _RenderViewport(
    horizontalOffset: horizontalOffset,
    horizontalAxisDirection: horizontalAxisDirection,
    verticalOffset: verticalOffset,
    verticalAxisDirection: verticalAxisDirection,
    childManager: context as TwoDimensionalChildManager,
    delegate: delegate,
    mainAxis: mainAxis,
  );

  @override
  void updateRenderObject(BuildContext context, _RenderViewport renderObject) {
    renderObject
      ..horizontalOffset = horizontalOffset
      ..verticalOffset = verticalOffset
      ..delegate = delegate;
  }
}

class _RenderViewport extends RenderTwoDimensionalViewport {
  _RenderViewport({
    required super.horizontalOffset,
    required super.horizontalAxisDirection,
    required super.verticalOffset,
    required super.verticalAxisDirection,
    required super.childManager,
    required super.delegate,
    required super.mainAxis,
  });

  int layouts = 0;

  @override
  void layoutChildSequence() {
    layouts++;
    final start = (verticalOffset.pixels / 200).floor();
    final end = math.min(
      6,
      ((verticalOffset.pixels + viewportDimension.height) / 200).ceil(),
    );
    for (var row = start; row < end; row++) {
      final child = buildOrObtainChildFor(
        ChildVicinity(xIndex: 0, yIndex: row),
      )!;
      child.layout(BoxConstraints.tight(const Size(200, 200)));
      parentDataOf(child).layoutOffset = Offset(
        0,
        200.0 * row - verticalOffset.pixels,
      );
    }
    horizontalOffset.applyContentDimensions(0, 0);
    verticalOffset.applyContentDimensions(0, 1200 - viewportDimension.height);
  }
}

void main() {
  for (final initial in [false, true]) {
    for (final boundary in [false, true]) {
      testWidgets(
        'An explicit 2D keep-alive request parks and releases the same cell (initial: $initial, paint boundary: $boundary)',
        (tester) async {
          final controller = ScrollController();
          final keep = ValueNotifier(initial);
          final key = GlobalKey();
          final delegate = TwoDimensionalChildBuilderDelegate(
            maxXIndex: 0,
            maxYIndex: 5,
            addAutomaticKeepAlives: false,
            addRepaintBoundaries: false,
            builder: (_, vicinity) => vicinity.yIndex == 0
                ? ValueListenableBuilder<bool>(
                    valueListenable: keep,
                    builder: (_, alive, _) => KeepAlive(
                      keepAlive: alive,
                      child: boundary
                          ? RepaintBoundary(child: SizedBox.expand(key: key))
                          : SizedBox.expand(key: key),
                    ),
                  )
                : const SizedBox.expand(),
          );
          addTearDown(controller.dispose);
          addTearDown(keep.dispose);
          addTearDown(delegate.dispose);
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: Center(
                child: SizedBox(
                  width: 200,
                  height: 600,
                  child: _Grid(
                    delegate: delegate,
                    verticalDetails: ScrollableDetails.vertical(
                      controller: controller,
                    ),
                  ),
                ),
              ),
            ),
          );
          final first = key.currentContext;
          expect(first, isNotNull);
          final render = tester.renderObject<_RenderViewport>(
            find.byType(_Viewport),
          );
          if (!initial) {
            final count = render.layouts;
            keep.value = true;
            await tester.pump();
            expect(
              render.layouts,
              count,
              reason: 'enabling a live cell needs no layout',
            );
          }
          controller.jumpTo(600);
          await tester.pump();
          expect(key.currentContext, same(first));
          controller.jumpTo(0);
          await tester.pump();
          expect(key.currentContext, same(first));
          controller.jumpTo(600);
          await tester.pump();
          expect(key.currentContext, same(first));
          keep.value = false;
          await tester.pump();
          expect(key.currentContext, isNull);
          expect(controller.offset, 600);
        },
      );
    }
  }
}
