import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

class _RecordingCanvas implements Canvas {
  final calls = <(Path, PaintingStyle, double)>[];

  @override
  void drawPath(Path path, Paint paint) {
    calls.add((Path.from(path), paint.style, paint.strokeWidth));
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  test('a short LinearBorder preserves its signed painted edge geometry', () {
    final edge = LinearBorderEdge();
    final border = LinearBorder(
      side: const BorderSide(width: 8),
      start: edge,
      top: edge,
      bottom: edge,
    );
    for (final direction in TextDirection.values) {
      final left = direction == TextDirection.ltr ? 0.0 : 22.0;
      for (final (height, y, verticalHeight) in [
        (10.0, -6.0, 6.0),
        (16.0, 0.0, 0.0),
        (18.0, 0.0, 2.0),
      ]) {
        final canvas = _RecordingCanvas();
        border.paint(
          canvas,
          Rect.fromLTWH(0, 0, 30, height),
          textDirection: direction,
        );
        expect(canvas.calls.length, 3);
        final (path, style, strokeWidth) = canvas.calls.first;
        expect(path.getBounds(), Rect.fromLTWH(left, y, 8, verticalHeight));
        expect(
          style,
          verticalHeight == 0 ? PaintingStyle.stroke : PaintingStyle.fill,
        );
        expect(strokeWidth, 0);
        if (verticalHeight > 0) {
          expect(
            path.contains(Offset(left + 4, y + verticalHeight / 2)),
            isTrue,
          );
          expect(path.contains(Offset(15, y + verticalHeight / 2)), isFalse);
        }
        expect(
          canvas.calls[1].$1.getBounds(),
          const Rect.fromLTWH(0, 0, 30, 8),
        );
        expect(
          canvas.calls[2].$1.getBounds(),
          Rect.fromLTWH(0, height - 8, 30, 8),
        );
      }
    }
  });
}
