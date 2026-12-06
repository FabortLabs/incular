import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('repeated moves do not extend an undrawn contour', () {
    final move = ui.Path()
      ..moveTo(90, 100)
      ..moveTo(20, 30);
    expect(move.getBounds(), const ui.Rect.fromLTRB(20, 30, 20, 30));
    expect(move.computeMetrics(), isEmpty);
    move.lineTo(35, 52);
    expect(move.getBounds(), const ui.Rect.fromLTRB(20, 30, 35, 52));
    expect(move.computeMetrics().length, 1);

    final relative = ui.Path()
      ..relativeMoveTo(90, 100)
      ..relativeMoveTo(-70, -70)
      ..lineTo(35, 52);
    expect(relative.getBounds(), move.getBounds());
    expect(
      relative.computeMetrics().single.length,
      move.computeMetrics().single.length,
    );
  });

  test('closing twice adds no metric and an empty close keeps its origin', () {
    final pointOnly = ui.Path()
      ..moveTo(90, 100)
      ..close();
    expect(pointOnly.getBounds(), const ui.Rect.fromLTRB(90, 100, 90, 100));
    expect(pointOnly.computeMetrics(), isEmpty);
    pointOnly.lineTo(35, 52);
    final continued = pointOnly.computeMetrics().single;
    expect(continued.isClosed, isFalse);
    expect(
      continued.getTangentForOffset(0)?.position,
      const ui.Offset(90, 100),
    );
    expect(
      continued.getTangentForOffset(continued.length)?.position,
      const ui.Offset(35, 52),
    );

    final closed = ui.Path()
      ..moveTo(12, 14)
      ..lineTo(28, 43)
      ..close();
    final original = closed.computeMetrics().single;
    expect(original.isClosed, isTrue);
    closed.close();
    expect(closed.computeMetrics().single.length, original.length);
  });
}
