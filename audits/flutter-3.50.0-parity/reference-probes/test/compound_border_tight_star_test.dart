import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

class _RecordingCanvas implements Canvas {
  final redPaths = <Path>[];

  @override
  void drawPath(Path path, Paint paint) {
    if (paint.color == const Color(0xFFFF0000)) redPaths.add(Path.from(path));
  }

  @override
  void drawDRRect(RRect outer, RRect inner, Paint paint) {}

  @override
  void drawRect(Rect rect, Paint paint) {}

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void check(Path path, Rect expected) {
  final actual = path.getBounds();
  expect(actual.left, closeTo(expected.left, 0.0001));
  expect(actual.top, closeTo(expected.top, 0.0001));
  expect(actual.right, closeTo(expected.right, 0.0001));
  expect(actual.bottom, closeTo(expected.bottom, 0.0001));
  expect(path.contains(expected.center), isTrue);
}

void main() {
  test('an outer border deflates the full signed bounds for an inner star', () {
    const outer = RoundedRectangleBorder(
      side: BorderSide(width: 12, color: Color(0xFF0000FF)),
    );
    const star = StarBorder(
      points: 4,
      squash: 1,
      side: BorderSide(width: 4, color: Color(0xFFFF0000)),
    );
    final combined = star + outer;
    for (final (height, stroke, inner) in [
      (
        10.0,
        const Rect.fromLTWH(14, -4, 2, 18),
        const Rect.fromLTWH(14, -6, 2, 22),
      ),
      (
        40.0,
        const Rect.fromLTWH(14, 14, 2, 12),
        const Rect.fromLTWH(14, 16, 2, 8),
      ),
    ]) {
      final bounds = Rect.fromLTWH(0, 0, 30, height);
      final canvas = _RecordingCanvas();
      combined.paint(canvas, bounds, textDirection: TextDirection.ltr);
      check(canvas.redPaths.single, stroke);
      check(
        combined.getInnerPath(bounds, textDirection: TextDirection.ltr),
        inner,
      );
    }
  });
}
