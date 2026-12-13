import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('bounds after a pending move', () {
    for (final (name, path, bounds) in [
      (
        'line then move',
        ui.Path()
          ..moveTo(1, 2)
          ..lineTo(4, 6)
          ..moveTo(22, 24),
        const ui.Rect.fromLTRB(1, 2, 4, 6),
      ),
      (
        'line then move close',
        ui.Path()
          ..moveTo(1, 2)
          ..lineTo(4, 6)
          ..moveTo(22, 24)
          ..close(),
        const ui.Rect.fromLTRB(1, 2, 22, 24),
      ),
      (
        'move close then move',
        ui.Path()
          ..moveTo(1, 2)
          ..close()
          ..moveTo(22, 24),
        const ui.Rect.fromLTRB(1, 2, 1, 2),
      ),
      (
        'line close then move',
        ui.Path()
          ..moveTo(1, 2)
          ..lineTo(4, 6)
          ..close()
          ..moveTo(22, 24),
        const ui.Rect.fromLTRB(1, 2, 4, 6),
      ),
      (
        'line then move then draw',
        ui.Path()
          ..moveTo(1, 2)
          ..lineTo(4, 6)
          ..moveTo(22, 24)
          ..lineTo(26, 29),
        const ui.Rect.fromLTRB(1, 2, 26, 29),
      ),
    ]) {
      expect(path.getBounds(), bounds, reason: name);
    }
  });
}
