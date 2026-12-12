import 'dart:ui' as ui;

import 'package:flutter/widgets.dart' show Matrix4;
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'conic control points are retained by bounds, addPath and transforms',
    () {
      final path = ui.Path()
        ..moveTo(4, 6)
        ..conicTo(50, -70, 80, 25, .4)
        ..lineTo(88, 40);
      expect(path.getBounds(), const ui.Rect.fromLTRB(4, -70, 88, 40));
      final copied = ui.Path()
        ..moveTo(10, 4)
        ..lineTo(20, 7)
        ..addPath(path, const ui.Offset(5, -3));
      expect(copied.getBounds(), const ui.Rect.fromLTRB(9, -73, 93, 37));
      final quarterTurn = Matrix4.identity()
        ..setEntry(0, 0, 0)
        ..setEntry(0, 1, -1)
        ..setEntry(1, 0, 1)
        ..setEntry(1, 1, 0);
      expect(
        path.transform(quarterTurn.storage).getBounds(),
        const ui.Rect.fromLTRB(-40, 4, 70, 88),
      );
      for (final weight in [2.0, 1000.0]) {
        final curved = ui.Path()
          ..moveTo(4, 6)
          ..conicTo(50, -70, 80, 25, weight)
          ..lineTo(88, 40);
        expect(
          curved.getBounds(),
          const ui.Rect.fromLTRB(4, -70, 88, 40),
          reason: '$weight',
        );
      }
    },
  );
}
