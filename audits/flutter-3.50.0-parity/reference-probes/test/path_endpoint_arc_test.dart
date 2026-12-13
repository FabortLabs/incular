import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const start = ui.Offset(100, 50);
const end = ui.Offset(60, 70);
const radius = ui.Radius.elliptical(40, 20);

ui.Path prefix() => ui.Path()..moveTo(start.dx, start.dy);
ui.Offset from(ui.PathMetric m) => m.getTangentForOffset(0)!.position;
ui.Offset to(ui.PathMetric m) => m.getTangentForOffset(m.length)!.position;

void expectBounds(ui.Path path, List<double> want) {
  final rect = path.getBounds();
  final got = [rect.left, rect.top, rect.right, rect.bottom];
  for (var i = 0; i < want.length; i++) {
    expect(got[i], closeTo(want[i], 0.00015));
  }
}

void main() {
  test('endpoint flags and degree rotation select exact arc controls', () {
    for (final (rotation, large, clockwise, bounds) in [
      (0.0, false, true, [60.0, 50.0, 100.0, 70.0]),
      (0.0, true, false, [20.0, 30.0, 100.0, 70.0]),
      (0.0, true, true, [60.0, 50.0, 140.0, 90.0]),
      (30.0, false, false, [38.914246, 31.690758, 100.0, 70.0]),
      (30.0, false, true, [60.0, 50.0, 121.08573, 88.309235]),
      (30.0, true, false, [20.13147, 18.748901, 100.0, 70.0]),
      (30.0, true, true, [60.0, 50.0, 139.8685, 101.25108]),
      (90.0, false, true, [60.0, 50.0, 104.98779, 109.975586]),
    ]) {
      final arc = prefix()
        ..arcToPoint(
          end,
          radius: radius,
          rotation: rotation,
          largeArc: large,
          clockwise: clockwise,
        );
      final metric = arc.computeMetrics().single;
      expect(metric.isClosed, isFalse);
      expect(from(metric), start);
      expect(to(metric), end);
      expectBounds(arc, bounds);
    }
  });

  test('undersized radii grow and negative radii use their magnitudes', () {
    final positive = prefix()..arcToPoint(end, radius: radius);
    final negative = prefix()
      ..arcToPoint(end, radius: const ui.Radius.elliptical(-40, -20));
    expect(negative.getBounds(), positive.getBounds());
    expect(
      negative.computeMetrics().single.length,
      positive.computeMetrics().single.length,
    );
    final expanded = prefix()
      ..arcToPoint(end, radius: const ui.Radius.elliptical(10, 5));
    expectBounds(expanded, [60, 50, 120.00001, 80.00001]);
  });

  test('default, zero, tiny sweep, and coincident endpoint cases', () {
    for (final radius in [
      ui.Radius.zero,
      const ui.Radius.elliptical(0, 30),
      const ui.Radius.circular(40000000),
    ]) {
      final line = prefix()..arcToPoint(end, radius: radius);
      final metric = line.computeMetrics().single;
      expect(metric.length, closeTo(44.721359, 0.00001));
      expect(to(metric), end);
      expectBounds(line, [60, 50, 100, 70]);
    }
    final defaults = prefix()..arcToPoint(end);
    expect(
      defaults.computeMetrics().single.length,
      closeTo(44.721359, 0.00001),
    );
    final coincident = prefix()..arcToPoint(start, radius: radius);
    expect(coincident.computeMetrics(), isEmpty);
    expect(coincident.getBounds(), ui.Rect.fromPoints(start, start));
  });

  test('relative endpoint uses the last recorded point even after close', () {
    const radius = ui.Radius.circular(30);
    const delta = ui.Offset(30, 20);
    final empty = ui.Path()..relativeArcToPoint(delta, radius: radius);
    expect(from(empty.computeMetrics().single), ui.Offset.zero);
    expect(to(empty.computeMetrics().single), delta);
    expectBounds(empty, [0, -1.2771374, 30, 20]);

    for (final relative in [true, false]) {
      final closed = ui.Path()
        ..moveTo(10, 12)
        ..lineTo(14, 9)
        ..close();
      if (relative) {
        closed.relativeArcToPoint(delta, radius: radius);
      } else {
        closed.arcToPoint(const ui.Offset(40, 32), radius: radius);
      }
      final metrics = closed.computeMetrics().toList();
      expect(metrics.map((m) => m.isClosed), [true, false]);
      expect(from(metrics.last), const ui.Offset(10, 12));
      expect(
        to(metrics.last),
        relative ? const ui.Offset(44, 29) : const ui.Offset(40, 32),
      );
      expectBounds(closed, relative ? [10, 6.579364, 44, 29] : [10, 9, 40, 32]);
    }
  });
}
