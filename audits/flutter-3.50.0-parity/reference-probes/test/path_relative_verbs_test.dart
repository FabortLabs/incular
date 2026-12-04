import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('relative path verbs use the current contour and its closed origin', () {
    final verbs = <String, void Function(ui.Path)>{
      'line': (path) => path.relativeLineTo(18, 7),
      'quadratic': (path) => path.relativeQuadraticBezierTo(10, 18, 18, 7),
      'cubic': (path) => path.relativeCubicTo(2, 14, 11, 16, 18, 7),
      'conic': (path) => path.relativeConicTo(10, 18, 18, 7, .4),
    };
    for (final entry in verbs.entries) {
      final fresh = ui.Path();
      entry.value(fresh);
      final open = ui.Path()
        ..moveTo(22, 31)
        ..lineTo(28, 43);
      entry.value(open);
      final closed = ui.Path()
        ..moveTo(22, 31)
        ..lineTo(28, 43)
        ..lineTo(41, 38)
        ..close();
      entry.value(closed);
      final bottom = switch (entry.key) {
        'line' => (7.0, 50.0, 43.0),
        'cubic' => (16.0, 59.0, 47.0),
        _ => (18.0, 61.0, 49.0),
      };
      expectPath(
        fresh,
        1,
        ui.Offset.zero,
        const ui.Offset(18, 7),
        ui.Rect.fromLTRB(0, 0, 18, bottom.$1),
      );
      expectPath(
        open,
        1,
        const ui.Offset(22, 31),
        const ui.Offset(46, 50),
        ui.Rect.fromLTRB(22, 31, 46, bottom.$2),
      );
      expectPath(
        closed,
        2,
        const ui.Offset(22, 31),
        const ui.Offset(40, 38),
        ui.Rect.fromLTRB(22, 31, 41, bottom.$3),
      );
    }
    final moved = ui.Path()
      ..moveTo(22, 31)
      ..lineTo(28, 43)
      ..close()
      ..relativeMoveTo(4, 6)
      ..relativeLineTo(18, 7);
    expectPath(
      moved,
      2,
      const ui.Offset(26, 37),
      const ui.Offset(44, 44),
      const ui.Rect.fromLTRB(22, 31, 44, 44),
    );
  });
}

void expectPath(
  ui.Path path,
  int count,
  ui.Offset start,
  ui.Offset end,
  ui.Rect bounds,
) {
  final contours = path.computeMetrics().toList();
  expect(contours.length, count);
  final contour = contours.last;
  expect(contour.getTangentForOffset(0)?.position, start);
  expect(contour.getTangentForOffset(contour.length)?.position, end);
  expect(path.getBounds(), bounds);
}
