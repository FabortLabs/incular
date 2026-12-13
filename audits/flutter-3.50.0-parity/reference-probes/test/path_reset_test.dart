import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'reset discards closed and pending contours before the next relative verb',
    () {
      final path = ui.Path()
        ..moveTo(12, 14)
        ..conicTo(30, -100, 40, 25, 0.4)
        ..close()
        ..moveTo(300, 400);
      path.reset();
      expect(path.computeMetrics(), isEmpty);
      expect(path.getBounds(), ui.Rect.zero);
      path.relativeLineTo(8, 6);
      expect(path.getBounds(), const ui.Rect.fromLTRB(0, 0, 8, 6));
      final line = path.computeMetrics().single;
      expect(line.getTangentForOffset(0)?.position, ui.Offset.zero);
      expect(line.length, 10);
    },
  );
}
