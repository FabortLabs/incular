import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

ui.Offset first(ui.PathMetric m) => m.getTangentForOffset(0)!.position;
ui.Offset last(ui.PathMetric m) => m.getTangentForOffset(m.length)!.position;

void main() {
  test(
    'measured intervals clamp, cross joins, and do not add a close verb',
    () {
      for (final closed in [false, true]) {
        final path = ui.Path()
          ..moveTo(10, 10)
          ..lineTo(20, 10)
          ..lineTo(20, 30);
        if (closed) {
          path.close();
        }
        final m = path.computeMetrics().single;
        final part = m.extractPath(5, 15).computeMetrics().single;
        expect(part.length, 10);
        expect(first(part), const ui.Offset(15, 10));
        expect(last(part), const ui.Offset(20, 15));
        final noMove = m
            .extractPath(5, 15, startWithMoveTo: false)
            .computeMetrics()
            .single;
        expect(noMove.length, closeTo(27.36068, 0.00015));
        expect(first(noMove), ui.Offset.zero);
        final full = m.extractPath(-1, 100).computeMetrics().single;
        expect(full.length, m.length);
        expect(full.isClosed, isFalse);
        expect(
          last(full),
          closed ? const ui.Offset(10, 10) : const ui.Offset(20, 30),
        );
        for (final (start, end) in [
          (18.0, 8.0),
          (double.nan, 10.0),
          (100.0, 110.0),
          (-10.0, -5.0),
        ]) {
          final empty = m.extractPath(start, end);
          expect(empty.getBounds(), ui.Rect.zero);
          expect(empty.computeMetrics(), isEmpty);
        }
        final point = m.extractPath(10, 10);
        expect(point.getBounds(), const ui.Rect.fromLTRB(20, 10, 20, 10));
        expect(point.computeMetrics(), isEmpty);
        expect(
          m.extractPath(10, 10, startWithMoveTo: false).getBounds(),
          ui.Rect.zero,
        );
      }
    },
  );

  test('Bezier and conic subpaths preserve source control geometry', () {
    final quad = ui.Path()
      ..moveTo(10, 20)
      ..quadraticBezierTo(65, 90, 110, 30);
    final cubic = ui.Path()
      ..moveTo(10, 20)
      ..cubicTo(10, 20, 86, -38, 113, 90);
    final conic = ui.Path()
      ..moveTo(10, 20)
      ..conicTo(65, 90, 110, 30, 0.4);
    for (final (path, length, bounds) in [
      (quad, 67.835335, [26.620346, 38.399723, 87.8181, 68.783905]),
      (cubic, 85.2238, [38.213516, 4.1560955, 101.92232, 52.827415]),
      (conic, 61.059746, [27.12896, 33.54157, 86.4977, 48.75705]),
    ]) {
      final m = path.computeMetrics().single;
      final start = m.length * 0.2;
      final end = m.length * 0.75;
      final excerpt = m.extractPath(start, end);
      final rect = excerpt.getBounds();
      final got = [rect.left, rect.top, rect.right, rect.bottom];
      for (var i = 0; i < got.length; ++i) {
        expect(got[i], closeTo(bounds[i], 0.00015));
      }
      final measured = excerpt.computeMetrics().single;
      expect(measured.length, closeTo(length, 0.00015));
      expect(
        (first(measured) - m.getTangentForOffset(start)!.position).distance,
        lessThan(0.00015),
      );
      expect(
        (last(measured) - m.getTangentForOffset(end)!.position).distance,
        lessThan(0.00015),
      );
      expect(m.extractPath(0, m.length).getBounds(), path.getBounds());
    }
  });
}
