import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Wheel semantics follow the painted noncentered row', (
    tester,
  ) async {
    final scroll = ScrollController(initialScrollOffset: 106);
    addTearDown(scroll.dispose);
    Widget scene(double offAxisFraction) => Directionality(
      textDirection: TextDirection.ltr,
      child: Center(
        child: SizedBox.square(
          dimension: 400,
          child: ListWheelScrollView(
            controller: scroll,
            itemExtent: 60,
            offAxisFraction: offAxisFraction,
            children: [
              for (var i = 0; i < 6; i++)
                Semantics(
                  key: ValueKey(i),
                  container: true,
                  label: 'row $i',
                  onTap: () {},
                  child: const SizedBox(width: 100, child: Placeholder()),
                ),
            ],
          ),
        ),
      ),
    );
    await tester.pumpWidget(scene(0.15));
    await tester.pump();
    int? retained;
    for (final (pixels, camera) in [
      (106.0, null),
      (112.0, null),
      (106.0, null),
      (106.0, -0.15),
    ]) {
      if (camera != null) {
        await tester.pumpWidget(scene(camera));
        await tester.pump();
      }
      if (pixels != scroll.offset) {
        scroll.jumpTo(pixels);
        await tester.pump();
      }
      final selector = find.byKey(const ValueKey(1));
      final render = tester.renderObject<RenderBox>(selector);
      final painted = MatrixUtils.transformRect(
        render.getTransformTo(null),
        Offset.zero & render.size,
      );
      final node = tester.getSemantics(selector);
      retained ??= node.id;
      expect(node.id, retained);

      var transform = Matrix4.identity();
      for (SemanticsNode? part = node; part != null; part = part.parent) {
        if (part.transform case final basis?) {
          transform = basis.clone()..multiply(transform);
        }
      }
      final physical = MatrixUtils.transformRect(transform, node.rect);
      final ratio = tester.view.devicePixelRatio;
      final accessible = Rect.fromLTRB(
        physical.left / ratio,
        physical.top / ratio,
        physical.right / ratio,
        physical.bottom / ratio,
      );
      if (pixels == 106 && camera == null) {
        const inside = Offset(349.95, 224.2);
        const outside = Offset(349.95, 281.2);
        expect(accessible.contains(inside), isTrue);
        expect(accessible.contains(outside), isTrue);
        final viewerToRow = Matrix4.inverted(
          PointerEvent.removePerspectiveTransform(render.getTransformTo(null)),
        );
        expect(
          render.size.contains(MatrixUtils.transformPoint(viewerToRow, inside)),
          isTrue,
        );
        expect(
          render.size.contains(
            MatrixUtils.transformPoint(viewerToRow, outside),
          ),
          isFalse,
        );
      }
      expect(accessible.left, closeTo(painted.left, 0.002));
      expect(accessible.top, closeTo(painted.top, 0.002));
      expect(accessible.right, closeTo(painted.right, 0.002));
      expect(accessible.bottom, closeTo(painted.bottom, 0.002));
    }
  });
}
