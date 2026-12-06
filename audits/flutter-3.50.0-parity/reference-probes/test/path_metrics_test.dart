import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void expectTangent(ui.PathMetric metric, double d, List<double> expected) {
  final tangent = metric.getTangentForOffset(d)!;
  final actual = [
    tangent.position.dx,
    tangent.position.dy,
    tangent.vector.dx,
    tangent.vector.dy,
  ];
  for (var i = 0; i < expected.length; i++) {
    expect(actual[i], closeTo(expected[i], 0.00015));
  }
}

void main() {
  test('metric iteration and clamping exclude zero-length contours', () {
    final path = ui.Path()
      ..moveTo(5, 5)
      ..moveTo(10, 10)
      ..lineTo(20, 10)
      ..lineTo(20, 30)
      ..moveTo(80, 80)
      ..lineTo(80, 80)
      ..close()
      ..moveTo(100, 95)
      ..lineTo(104, 98)
      ..close()
      ..moveTo(500, 500);
    final metrics = path.computeMetrics().toList();
    expect(metrics.map((m) => m.contourIndex), [0, 1]);
    expect(metrics.map((m) => m.isClosed), [false, true]);
    expect(metrics.map((m) => m.length), [30, 10]);
    final first = metrics.first;
    expectTangent(first, double.negativeInfinity, [10, 10, 1, 0]);
    expectTangent(first, 10, [20, 10, 1, 0]);
    expectTangent(first, 15, [20, 15, 0, 1]);
    expectTangent(first, double.infinity, [20, 30, 0, 1]);
    expect(first.getTangentForOffset(double.nan), isNull);
    expect(first.getTangentForOffset(15)!.angle, -math.pi / 2);
    expectTangent(metrics.last, 10, [100, 95, -0.8, -0.6]);

    final closed = path.computeMetrics(forceClosed: true).first;
    expect(closed.isClosed, isTrue);
    expect(closed.length, closeTo(52.36068, 0.00015));
    expectTangent(closed, closed.length, [10, 10, -0.4472136, -0.8944272]);
    expect(path.computeMetrics().first.isClosed, isFalse);
  });

  test('metrics sample quadratic, cubic and rational conic source curves', () {
    final quad = ui.Path()
      ..moveTo(10, 20)
      ..quadraticBezierTo(65, 90, 110, 30);
    final cubic = ui.Path()
      ..moveTo(10, 20)
      ..cubicTo(10, 20, 86, -38, 113, 90);
    final conic = ui.Path()
      ..moveTo(10, 20)
      ..conicTo(65, 90, 110, 30, 0.4);
    final arc = ui.Path()
      ..arcTo(const ui.Rect.fromLTWH(20, 30, 80, 40), 0, math.pi / 2, false);
    for (final (path, length, sample) in [
      (quad, 123.60851, [58.220043, 56.837704, 0.97884506, 0.20460303]),
      (cubic, 155.01335, [81.01556, 20.372833, 0.7286965, 0.68483675]),
      (conic, 110.15894, [58.636623, 43.252075, 0.9918128, 0.12770006]),
      (arc, 48.31729, [83.993256, 66.002525, -0.93637985, 0.35098827]),
    ]) {
      final metric = path.computeMetrics().single;
      expect(metric.length, closeTo(length, 0.00015));
      expectTangent(metric, metric.length * 0.5, sample);
    }
    expectTangent(cubic.computeMetrics().single, 0, [
      10,
      20,
      0.79495126,
      -0.6066733,
    ]);
  });

  test('metric snapshot is not changed by later drawing or reset', () {
    final path = ui.Path()
      ..moveTo(5, 10)
      ..lineTo(8, 14);
    final snapshot = path.computeMetrics();
    path.lineTo(18, 14);
    expect(path.computeMetrics().single.length, 15);
    path.reset();
    expect(path.computeMetrics(), isEmpty);
    final old = snapshot.single;
    expect(old.length, 5);
    expectTangent(old, 0, [5, 10, 0.6, 0.8]);
  });
}
