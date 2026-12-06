import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const bounds = ui.Rect.fromLTRB(20, 30, 100, 70);
const reflected = ui.Rect.fromLTRB(100, 30, 20, 70);
const center = ui.Offset(60, 50);

ui.Offset start(ui.PathMetric m) => m.getTangentForOffset(0)!.position;
ui.Offset end(ui.PathMetric m) => m.getTangentForOffset(m.length)!.position;

void main() {
  test('each closed primitive uses its own starting point and direction', () {
    final rectangle = ui.Path()..addRect(bounds);
    final oval = ui.Path()..addOval(bounds);
    for (final (path, first) in [
      (rectangle, const ui.Offset(20, 30)),
      (oval, const ui.Offset(100, 50)),
    ]) {
      final metric = path.computeMetrics().single;
      expect(metric.isClosed, isTrue);
      expect(start(metric), first);
      expect(end(metric), first);
      expect(path.getBounds(), bounds);
      expect(path.contains(center), isTrue);
    }
    expect(rectangle.computeMetrics().single.length, 240);
    expect(oval.contains(const ui.Offset(21, 31)), isFalse);
  });

  test('reflected inputs preserve direction, not just sorted bounds', () {
    for (final oval in [false, true]) {
      final mirrored = ui.Path();
      final both = ui.Path();
      if (oval) {
        mirrored.addOval(reflected);
        both
          ..addOval(bounds)
          ..addOval(reflected);
      } else {
        mirrored.addRect(reflected);
        both
          ..addRect(bounds)
          ..addRect(reflected);
      }
      expect(mirrored.getBounds(), bounds);
      expect(
        start(mirrored.computeMetrics().single),
        oval ? const ui.Offset(20, 50) : const ui.Offset(100, 30),
      );
      expect(both.contains(center), isFalse);
    }
  });

  test('degenerate ovals preserve the supplied bounds', () {
    for (final (rect, first, length) in [
      (const ui.Rect.fromLTRB(20, 30, 20, 70), const ui.Offset(20, 50), 80),
      (const ui.Rect.fromLTRB(20, 30, 100, 30), const ui.Offset(100, 30), 160),
      (const ui.Rect.fromLTRB(20, 30, 20, 30), const ui.Offset(20, 30), 0),
    ]) {
      final oval = ui.Path()..addOval(rect);
      expect(oval.getBounds(), rect);
      if (length == 0) {
        expect(oval.computeMetrics(), isEmpty);
      } else {
        final metric = oval.computeMetrics().single;
        expect(metric.length, length);
        expect(metric.isClosed, isTrue);
        expect(start(metric), first);
      }
    }
  });

  test('polygon starts a new contour and closes only when requested', () {
    const points = [ui.Offset(100, 50), ui.Offset(120, 70), ui.Offset(80, 80)];
    for (final close in [false, true]) {
      for (var count = 0; count <= points.length; count++) {
        final path = ui.Path()..addPolygon(points.take(count).toList(), close);
        if (count < 2) {
          expect(path.computeMetrics(), isEmpty);
          expect(
            path.getBounds(),
            count == 0
                ? ui.Rect.zero
                : ui.Rect.fromPoints(points.first, points.first),
          );
        } else {
          final metric = path.computeMetrics().single;
          expect(metric.isClosed, close);
          expect(start(metric), points.first);
          expect(end(metric), close ? points.first : points[count - 1]);
        }
      }
    }
    final compound = ui.Path()
      ..moveTo(10, 12)
      ..lineTo(14, 9)
      ..addPolygon([], true)
      ..addPolygon(points, false);
    final metrics = compound.computeMetrics().toList();
    expect(metrics, hasLength(2));
    expect(start(metrics.last), points.first);
  });
}
