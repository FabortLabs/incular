import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Morphology filters use independent integer radii and transparent exterior', () async {
    for (final (isDilate, rx, ry) in <(bool, double, double)>[
      (true, 2.0, 1.0),
      (false, 2.0, 1.0),
      (true, 1.49, 0.51),
      (false, 1.49, 0.51),
      (true, 1.5, 0.5),
      (false, 1.5, 0.5),
    ]) {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      const bounds = ui.Rect.fromLTWH(0, 0, 16, 14);
      final filter = isDilate
          ? ui.ImageFilter.dilate(radiusX: rx, radiusY: ry)
          : ui.ImageFilter.erode(radiusX: rx, radiusY: ry);
      canvas.saveLayer(bounds, ui.Paint()..imageFilter = filter);
      canvas.drawRect(
        const ui.Rect.fromLTWH(4, 4, 8, 6),
        ui.Paint()..color = const ui.Color(0xff508050),
      );
      canvas.restore();
      final picture = recorder.endRecording();
      final image = await picture.toImage(16, 14);
      final bytes = (await image.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!;
      final occupied = <(int, int)>[
        for (var y = 0; y < image.height; y++)
          for (var x = 0; x < image.width; x++)
            if (bytes.getUint8((y * image.width + x) * 4 + 3) != 0) (x, y),
      ];
      final (radiusX, radiusY) = (rx.round(), ry.round());
      final dx = isDilate ? radiusX : -radiusX;
      final dy = isDilate ? radiusY : -radiusY;
      expect(occupied, <(int, int)>[
        for (var y = 4 - dy; y < 10 + dy; y++)
          for (var x = 4 - dx; x < 12 + dx; x++) (x, y),
      ]);
      for (final (x, y) in occupied) {
        expect(bytes.getUint32((y * image.width + x) * 4), 0x508050ff);
      }
      image.dispose();
      picture.dispose();
    }
  });
}
