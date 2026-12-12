import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

class _RecordingCanvas implements Canvas {
  final redStrokeWidths = <double>[];

  @override
  void drawPath(Path path, Paint paint) {
    if (paint.color == const Color(0xFFFF0000))
      redStrokeWidths.add(paint.strokeWidth);
  }

  @override
  void drawDRRect(RRect outer, RRect inner, Paint paint) {}

  @override
  void drawRect(Rect rect, Paint paint) {}

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

ShapeBorder layer(double outside, double inside) =>
    StarBorder(
      points: 4,
      side: BorderSide(width: inside, color: const Color(0xFFFF0000)),
    ) +
    RoundedRectangleBorder(
      side: BorderSide(width: outside, color: const Color(0xFF0000FF)),
    );

void main() {
  test('two compound borders interpolate their retained paint layers', () {
    final a = layer(4, 2);
    final b = layer(12, 6);
    for (final (t, total, inner) in [(0.25, 9.0, 3.0), (0.75, 15.0, 5.0)]) {
      final border = ShapeBorder.lerp(a, b, t)!;
      expect(
        border.dimensions.resolve(TextDirection.ltr),
        EdgeInsets.all(total),
      );
      final canvas = _RecordingCanvas();
      border.paint(
        canvas,
        const Rect.fromLTWH(0, 0, 100, 80),
        textDirection: TextDirection.ltr,
      );
      expect(canvas.redStrokeWidths, [inner]);
    }
  });

  test(
    'incompatible incoming layer takes outer contour, extra layer scales',
    () {
      const single = BeveledRectangleBorder(
        side: BorderSide(width: 8, color: Color(0xFF008000)),
      );
      final compound =
          const RoundedRectangleBorder(
            side: BorderSide(width: 12, color: Color(0xFF0000FF)),
          ) +
          const StarBorder(
            points: 4,
            side: BorderSide(width: 4, color: Color(0xFFFF0000)),
          );
      const rect = Rect.fromLTWH(0, 0, 100, 80);
      const direction = TextDirection.ltr;
      const corner = Offset(1, 1);
      const center = Offset(50, 40);
      final incoming = ShapeBorder.lerp(single, compound, 0.25)!;
      final outgoing = ShapeBorder.lerp(compound, single, 0.75)!;
      for (final (border, touchesCorner) in [
        (incoming, false),
        (outgoing, true),
      ]) {
        expect(border.dimensions.resolve(direction), const EdgeInsets.all(10));
        final outer = border.getOuterPath(rect, textDirection: direction);
        expect(outer.contains(corner), touchesCorner);
        expect(outer.contains(center), isTrue);
        final canvas = _RecordingCanvas();
        border.paint(canvas, rect, textDirection: direction);
        expect(canvas.redStrokeWidths, [1.0]);
      }
    },
  );
}
