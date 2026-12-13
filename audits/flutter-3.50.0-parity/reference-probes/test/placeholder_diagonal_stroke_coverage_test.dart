import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('A Placeholder diagonal keeps its edge coverage away from contour crossings', () async {
    final paint = ui.Paint()
      ..color = const ui.Color(0xff455a64)
      ..style = ui.PaintingStyle.stroke
      ..strokeWidth = 2.0;
    final swatches = <List<int>>[];
    for (final full in <bool>[false, true]) {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      final path = ui.Path();
      if (full) {
        path
          ..addRect(const ui.Rect.fromLTWH(0, 0, 160, 120))
          ..moveTo(160, 0)
          ..lineTo(0, 120);
      }
      path
        ..moveTo(0, 0)
        ..lineTo(160, 120);
      canvas.drawPath(path, paint);
      final picture = recorder.endRecording();
      final image = await picture.toImage(160, 120);
      final data = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
      final alpha = <int>[
        for (var y = 27; y < 34; y++)
          for (var x = 37; x < 44; x++) data.getUint8((y * image.width + x) * 4 + 3),
      ];
      swatches.add(alpha);
      image.dispose();
      picture.dispose();
    }
    expect(swatches[0][9], 159);
    expect(swatches[1][9], 159);
    expect(swatches[0][31], 159);
    expect(swatches[1][31], 165);
    for (var i = 0; i < swatches[0].length; i++) {
      expect((swatches[0][i] - swatches[1][i]).abs(), lessThanOrEqualTo(6), reason: 'pixel $i');
    }
  });
}
