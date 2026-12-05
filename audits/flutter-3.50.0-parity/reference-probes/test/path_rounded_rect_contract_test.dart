import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'rounded rectangles start a closed clockwise contour at the lower left',
    () {
      final shape = RRect.fromRectAndCorners(
        const Rect.fromLTRB(10, 20, 110, 70),
        topLeft: const Radius.circular(8),
        topRight: const Radius.circular(12),
        bottomRight: const Radius.circular(4),
        bottomLeft: const Radius.circular(16),
      );
      final path = Path()
        ..moveTo(-10, -10)
        ..lineTo(-5, -10)
        ..addRRect(shape);
      final contours = path.computeMetrics().toList();
      expect(contours, hasLength(2));
      expect(contours.first.isClosed, false);
      expect(contours.last.isClosed, true);
      final start = contours.last.getTangentForOffset(0)!;
      expect(start.position, const Offset(10, 54));
      expect(start.vector, const Offset(0, -1));
      expect(path.contains(const Offset(10.5, 20.5)), false);
      expect(path.contains(const Offset(16, 26)), true);
      expect(path.contains(const Offset(60, 45)), true);
    },
  );

  test('straight, oval and collapsed rounded rectangles keep their metric defaults', () {
    const bounds = Rect.fromLTRB(10, 20, 110, 70);
    PathMetric metric(RRect shape) =>
        (Path()..addRRect(shape)).computeMetrics().single;
    final straight = metric(RRect.fromRectAndRadius(bounds, Radius.zero));
    expect(straight.getTangentForOffset(0)!.position, const Offset(10, 70));
    expect(straight.getTangentForOffset(0)!.vector, const Offset(0, -1));
    expect(straight.length, 300);
    final oval = metric(
      RRect.fromRectAndRadius(bounds, const Radius.elliptical(50, 25)),
    );
    expect(oval.getTangentForOffset(0)!.position, const Offset(10, 45));
    expect(oval.getTangentForOffset(0)!.vector, const Offset(0, -1));
    final collapsed = metric(
      RRect.fromRectAndRadius(
        const Rect.fromLTRB(10, 20, 10, 70),
        const Radius.circular(8),
      ),
    );
    expect(collapsed.length, 100);
    expect(collapsed.isClosed, true);
  });
  test('oversized radii share a scale and reflected bounds are sorted', () {
    const rect = Rect.fromLTRB(110, 70, 10, 20);
    final path = Path()
      ..addRRect(
        RRect.fromRectAndRadius(rect, const Radius.elliptical(200, 100)),
      );
    expect(path.getBounds(), const Rect.fromLTRB(10, 20, 110, 70));
    final start = path.computeMetrics().single.getTangentForOffset(0)!;
    expect(start.position, const Offset(10, 45));
    expect(start.vector, const Offset(0, -1));
    expect(path.contains(const Offset(10.5, 20.5)), false);
    expect(path.contains(const Offset(60, 45)), true);
  });
}
