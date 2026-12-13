import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const oval = ui.Rect.fromLTWH(20, 30, 80, 40);
const right = ui.Offset(100, 50);
const bottom = ui.Offset(60, 70);
const top = ui.Offset(60, 30);

ui.Offset start(ui.PathMetric metric) =>
    metric.getTangentForOffset(0)!.position;
ui.Offset end(ui.PathMetric metric) =>
    metric.getTangentForOffset(metric.length)!.position;

ui.Path openPrefix() => ui.Path()
  ..moveTo(10, 12)
  ..lineTo(14, 9);

void main() {
  test('oval arc axes, direction, and wrapping by the endpoint', () {
    for (final (sweep, endpoint, bounds) in [
      (math.pi / 2, bottom, const ui.Rect.fromLTRB(60, 50, 100, 70)),
      (-math.pi / 2, top, const ui.Rect.fromLTRB(60, 30, 100, 50)),
      (
        math.pi,
        const ui.Offset(20, 50),
        const ui.Rect.fromLTRB(20, 50, 100, 70),
      ),
      (5 * math.pi / 2, bottom, const ui.Rect.fromLTRB(60, 50, 100, 70)),
    ]) {
      final path = ui.Path()..arcTo(oval, 0, sweep, false);
      final metric = path.computeMetrics().single;
      expect(metric.isClosed, isFalse);
      expect(start(metric), right);
      expect(end(metric), endpoint);
      expect(path.getBounds(), bounds);
    }
  });

  test('arc joins only when requested, preserving the closed origin', () {
    final joined = openPrefix()..arcTo(oval, 0, math.pi / 2, false);
    final joinedMetric = joined.computeMetrics().single;
    expect(start(joinedMetric), const ui.Offset(10, 12));
    expect(end(joinedMetric), bottom);
    expect(joinedMetric.length, closeTo(148.59058, 0.00005));

    final separate = openPrefix()..arcTo(oval, 0, math.pi / 2, true);
    final added = openPrefix()..addArc(oval, 0, math.pi / 2);
    for (final path in [separate, added]) {
      final metrics = path.computeMetrics().toList();
      expect(metrics, hasLength(2));
      expect(start(metrics.last), right);
      expect(end(metrics.last), bottom);
    }

    final closed = openPrefix()
      ..close()
      ..arcTo(oval, 0, -math.pi / 2, false);
    final closedMetrics = closed.computeMetrics().toList();
    expect(closedMetrics.map((metric) => metric.isClosed), [true, false]);
    expect(start(closedMetrics.last), const ui.Offset(10, 12));
    expect(end(closedMetrics.last), top);

    final connected = ui.Path()
      ..arcTo(oval, 0, math.pi / 2, false)
      ..arcTo(oval, math.pi / 2, math.pi / 2, false);
    expect(
      connected.computeMetrics().single.length,
      closeTo(96.63458, 0.00005),
    );
  });

  test('zero sweep connects with arcTo only', () {
    final added = openPrefix()..addArc(oval, math.pi / 2, 0);
    expect(added.getBounds(), const ui.Rect.fromLTRB(10, 9, 14, 12));
    final joined = openPrefix()..arcTo(oval, math.pi / 2, 0, false);
    expect(end(joined.computeMetrics().single), bottom);
    expect(joined.getBounds(), const ui.Rect.fromLTRB(10, 9, 60, 70));
  });

  test('only addArc closes full sweeps started at a cardinal point', () {
    for (final (angle, sweep, begin) in [
      (0.0, 5 * math.pi / 2, right),
      (math.pi / 2, -2 * math.pi, bottom),
      (math.pi / 2 + 0.000001, 2 * math.pi, bottom),
    ]) {
      final path = ui.Path()..addArc(oval, angle, sweep);
      final metric = path.computeMetrics().single;
      expect(metric.isClosed, isTrue);
      expect(start(metric), begin);
      expect(end(metric), begin);
      expect(path.getBounds(), oval);
      expect(path.contains(oval.center), isTrue);
      expect(path.contains(const ui.Offset(21, 31)), isFalse);
    }
    for (final sweep in [2 * math.pi, -2 * math.pi]) {
      final path = ui.Path()..arcTo(oval, 0, sweep, false);
      expect(path.computeMetrics(), isEmpty);
      final y = sweep > 0 ? 50.000003814697266 : 49.999996185302734;
      expect(path.getBounds(), ui.Rect.fromLTRB(100, y, 100, y));
    }
  });

  test('directional rounding of long sweeps at a noncardinal start', () {
    final clockwise = ui.Path()..arcTo(oval, 0.3, 2 * math.pi, false);
    expect(clockwise.computeMetrics().single.isClosed, isFalse);
    expect(clockwise.contains(oval.center), isTrue);
    final bounds = clockwise.getBounds();
    expect(bounds.left, closeTo(9.965733, 0.00005));
    expect(bounds.top, closeTo(24.982866, 0.00005));
    expect(bounds.right, closeTo(110.03427, 0.00005));
    expect(bounds.bottom, closeTo(75.017136, 0.00005));

    final counterclockwise = ui.Path()..arcTo(oval, 0.3, -2 * math.pi, false);
    expect(counterclockwise.computeMetrics(), isEmpty);
    expect(counterclockwise.getBounds().size, ui.Size.zero);

    final almost = ui.Path()..arcTo(oval, 0, 2 * math.pi - 0.000001, false);
    expect(almost.computeMetrics().single.isClosed, isFalse);
    expect(almost.contains(oval.center), isTrue);
  });
  test('a point oval can connect but an empty added arc cannot', () {
    const point = ui.Rect.fromLTWH(100, 65, 0, 0);
    final added = openPrefix()..addArc(point, 0.2, math.pi / 2);
    expect(added.getBounds(), const ui.Rect.fromLTRB(10, 9, 14, 12));
    final joined = openPrefix()..arcTo(point, 0.2, math.pi / 2, false);
    expect(end(joined.computeMetrics().single), const ui.Offset(100, 65));
    expect(joined.getBounds(), const ui.Rect.fromLTRB(10, 9, 100, 65));
  });
}
