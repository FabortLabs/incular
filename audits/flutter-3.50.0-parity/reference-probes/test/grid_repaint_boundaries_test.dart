import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _TilePainter extends CustomPainter {
  _TilePainter(this.dirty, this.paintCount, this.color) : super(repaint: dirty);

  final ValueNotifier<int> dirty;
  final List<int> paintCount;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    paintCount[0]++;
    canvas.drawRect(Offset.zero & size, Paint()..color = color);
  }

  @override
  bool shouldRepaint(_TilePainter oldDelegate) =>
      dirty != oldDelegate.dirty || color != oldDelegate.color;
}

void main() {
  testWidgets('default and explicit grid tile layers isolate dirty painting', (
    WidgetTester tester,
  ) async {
    for (final bool? policy in [null, true, false]) {
      final keys = [GlobalKey(), GlobalKey()];
      final counts = [
        [0],
        [0],
      ];
      final dirty = [ValueNotifier(0), ValueNotifier(0)];
      Widget row(int i) => CustomPaint(
        key: keys[i],
        painter: _TilePainter(
          dirty[i],
          counts[i],
          i == 0 ? const Color(0xFFFFFFFF) : const Color(0xFF000000),
        ),
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: policy == null
              ? GridView.builder(
                  itemCount: 2,
                  gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
                    crossAxisCount: 2,
                    mainAxisExtent: 100,
                  ),
                  itemBuilder: (_, i) => row(i),
                )
              : GridView.builder(
                  itemCount: 2,
                  gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
                    crossAxisCount: 2,
                    mainAxisExtent: 100,
                  ),
                  addRepaintBoundaries: policy,
                  itemBuilder: (_, i) => row(i),
                ),
        ),
      );
      final sliver = tester.renderObject<RenderSliverGrid>(
        find.byType(SliverGrid),
      );
      RenderRepaintBoundary? boundaryFor(Key key) {
        RenderObject? ancestor = tester
            .renderObject<RenderCustomPaint>(find.byKey(key))
            .parent;
        while (ancestor != null && ancestor != sliver) {
          if (ancestor is RenderRepaintBoundary) {
            return ancestor;
          }
          ancestor = ancestor.parent;
        }
        return null;
      }

      final boundaries = keys.map(boundaryFor).toList();
      final layers = boundaries.map((row) => row?.debugLayer).toList();
      if (policy != false) {
        expect(boundaries.every((row) => row != null), isTrue);
        expect(layers.every((layer) => layer != null), isTrue);
        expect(layers[0], isNot(same(layers[1])));
      } else {
        expect(boundaries, [null, null]);
      }
      expect(counts.map((x) => x[0]), [1, 1]);

      dirty[0].value++;
      await tester.pump();
      expect(counts.map((x) => x[0]), policy == false ? [2, 2] : [2, 1]);
      expect(keys.map(boundaryFor).map((row) => row?.debugLayer), layers);
      await tester.pumpWidget(const SizedBox.shrink());
      for (final value in dirty) {
        value.dispose();
      }
    }
  });
}
