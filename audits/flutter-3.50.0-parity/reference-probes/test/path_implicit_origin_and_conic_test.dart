import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'first and post-close drawing verbs use the implicit contour origin',
    () {
      const end = ui.Offset(20, 10);
      const afterClose = ui.Offset(38, 21);
      final verbs = <String, void Function(ui.Path, ui.Offset)>{
        'line': (path, point) => path.lineTo(point.dx, point.dy),
        'quadratic': (path, point) =>
            path.quadraticBezierTo(10, 30, point.dx, point.dy),
        'cubic': (path, point) =>
            path.cubicTo(5, 30, 14, 30, point.dx, point.dy),
        'conic': (path, point) => path.conicTo(10, 30, point.dx, point.dy, 0.5),
      };
      for (final (name, draw) in verbs.entries.map(
        (entry) => (entry.key, entry.value),
      )) {
        final open = ui.Path()..close();
        draw(open, end);
        expectContour(open, 1, ui.Offset.zero, end, name);

        final closed = ui.Path()
          ..moveTo(12, 16)
          ..lineTo(25, 23)
          ..lineTo(31, 11)
          ..close();
        draw(closed, afterClose);
        expectContour(closed, 2, const ui.Offset(12, 16), afterClose, name);
      }
    },
  );

  test('nonpositive and exceptional conic weights take different paths', () {
    for (final (weight, hasControl, length) in [
      (-1.0, false, 22.36068),
      (0.0, false, 22.36068),
      (double.negativeInfinity, false, 22.36068),
      (double.infinity, true, 53.983455),
      (double.nan, true, 53.983455),
      (1.0, true, 34.322018),
    ]) {
      final path = ui.Path()..conicTo(10, 30, 20, 10, weight);
      expectContour(
        path,
        1,
        ui.Offset.zero,
        const ui.Offset(20, 10),
        '$weight',
      );
      expect(path.getBounds().bottom, hasControl ? 30 : 10, reason: '$weight');
      expect(
        path.contains(const ui.Offset(10, 17)),
        hasControl,
        reason: '$weight',
      );
      expect(
        path.computeMetrics().single.length,
        closeTo(length, 0.001),
        reason: '$weight',
      );
    }
  });
}

void expectContour(
  ui.Path path,
  int count,
  ui.Offset start,
  ui.Offset end,
  String reason,
) {
  final contours = path.computeMetrics().toList();
  expect(contours.length, count, reason: reason);
  final metric = contours.last;
  expect(metric.getTangentForOffset(0)?.position, start, reason: reason);
  expect(
    metric.getTangentForOffset(metric.length)?.position,
    end,
    reason: reason,
  );
}
