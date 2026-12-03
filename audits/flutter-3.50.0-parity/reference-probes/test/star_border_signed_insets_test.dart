import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

class _RecordingCanvas implements Canvas {
  final paths = <Path>[];
  final widths = <double>[];

  @override
  void drawPath(Path path, Paint paint) {
    paths.add(Path.from(path));
    widths.add(paint.strokeWidth);
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void checkBounds(Path path, Rect expected) {
  final actual = path.getBounds();
  expect(actual.left, closeTo(expected.left, 0.0001));
  expect(actual.top, closeTo(expected.top, 0.0001));
  expect(actual.right, closeTo(expected.right, 0.0001));
  expect(actual.bottom, closeTo(expected.bottom, 0.0001));
  expect(path.contains(expected.center), isTrue);
  expect(path.contains(expected.topLeft - const Offset(1, 1)), isFalse);
}

void main() {
  test('StarBorder keeps the signed paint rectangle when over-deflated', () {
    const star = StarBorder(points: 4, squash: 1, side: BorderSide(width: 20));
    for (final (source, inner, stroke) in [
      (
        const Rect.fromLTWH(0, 0, 10, 10),
        const Rect.fromLTWH(-10, -10, 30, 30),
        const Rect.fromLTWH(0, 0, 10, 10),
      ),
      (
        const Rect.fromLTWH(0, 0, 30, 10),
        const Rect.fromLTWH(10, -10, 10, 30),
        const Rect.fromLTWH(10, 0, 10, 10),
      ),
    ]) {
      checkBounds(star.getInnerPath(source), inner);
      final canvas = _RecordingCanvas();
      star.paint(canvas, source);
      expect(canvas.widths, [20.0]);
      checkBounds(canvas.paths.single, stroke);
    }
  });
}
