import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Viewport extends TwoDimensionalViewport {
  const _Viewport({
    required super.delegate,
    required super.horizontalOffset,
    required super.verticalOffset,
    required super.horizontalAxisDirection,
    required super.verticalAxisDirection,
    required super.clipBehavior,
  }) : super(mainAxis: Axis.vertical);

  @override
  RenderTwoDimensionalViewport createRenderObject(BuildContext context) =>
      _RenderViewport(
        horizontalOffset: horizontalOffset,
        verticalOffset: verticalOffset,
        horizontalAxisDirection: horizontalAxisDirection,
        verticalAxisDirection: verticalAxisDirection,
        delegate: delegate,
        childManager: context as TwoDimensionalChildManager,
        clipBehavior: clipBehavior,
      );
}

class _RenderViewport extends RenderTwoDimensionalViewport {
  _RenderViewport({
    required super.horizontalOffset,
    required super.verticalOffset,
    required super.horizontalAxisDirection,
    required super.verticalAxisDirection,
    required super.delegate,
    required super.childManager,
    required super.clipBehavior,
  }) : super(mainAxis: Axis.vertical);

  @override
  void layoutChildSequence() {
    for (var y = 0; y < 2; y++) {
      for (var x = 0; x < 2; x++) {
        final child = buildOrObtainChildFor(
          ChildVicinity(xIndex: x, yIndex: y),
        )!;
        child.layout(BoxConstraints.tight(const Size(200, 200)));
        parentDataOf(child).layoutOffset = Offset(
          200 * x.toDouble(),
          200 * y.toDouble(),
        );
      }
    }
    horizontalOffset.applyContentDimensions(0, 400 - size.width);
    verticalOffset.applyContentDimensions(0, 400 - size.height);
  }
}

void main() {
  for (final clip in [Clip.none, Clip.hardEdge]) {
    for (final reversed in [false, true]) {
      testWidgets(
        'partial cell hit edges under ${clip.name} (reverse=$reversed)',
        (tester) async {
          final taps = <ChildVicinity>[];
          final delegate = TwoDimensionalChildBuilderDelegate(
            maxXIndex: 1,
            maxYIndex: 1,
            builder: (_, cell) => GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () => taps.add(cell),
              child: const ColoredBox(color: Color(0xFF906000)),
            ),
          );
          addTearDown(delegate.dispose);

          const viewportKey = ValueKey('viewport');
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: Center(
                child: SizedBox(
                  width: 300,
                  height: 250,
                  child: KeyedSubtree(
                    key: viewportKey,
                    child: TwoDimensionalScrollable(
                      horizontalDetails: ScrollableDetails.horizontal(
                        reverse: reversed,
                      ),
                      verticalDetails: ScrollableDetails.vertical(
                        reverse: reversed,
                      ),
                      viewportBuilder: (_, vertical, horizontal) => _Viewport(
                        delegate: delegate,
                        horizontalOffset: horizontal,
                        verticalOffset: vertical,
                        horizontalAxisDirection: reversed
                            ? AxisDirection.left
                            : AxisDirection.right,
                        verticalAxisDirection: reversed
                            ? AxisDirection.up
                            : AxisDirection.down,
                        clipBehavior: clip,
                      ),
                    ),
                  ),
                ),
              ),
            ),
          );

          const first = ChildVicinity(xIndex: 0, yIndex: 0);
          const last = ChildVicinity(xIndex: 1, yIndex: 1);
          final origin = tester.getTopLeft(find.byKey(viewportKey));
          final Map<Offset, ChildVicinity?> cases = {
            Offset.zero: reversed ? last : first,
            (reversed ? const Offset(99, 49) : const Offset(199, 199)): reversed
                ? last
                : first,
            (reversed ? const Offset(100, 50) : const Offset(200, 200)):
                reversed ? first : last,
            const Offset(299, 249): reversed ? first : last,
            const Offset(-20, 20): null,
            const Offset(20, -20): null,
            const Offset(300, 20): null,
            const Offset(320, 20): null,
            const Offset(20, 250): null,
            const Offset(20, 270): null,
          };
          for (final MapEntry(:key, :value) in cases.entries) {
            taps.clear();
            await tester.tapAt(origin + key);
            await tester.pump();
            expect(
              taps,
              value == null ? isEmpty : <ChildVicinity>[value],
              reason: '$key',
            );
          }
        },
      );
    }
  }
}
