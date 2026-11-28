import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'an enclosing color filter preserves the blur outside its source rect',
    () async {
      const swapRedBlue = ui.ColorFilter.matrix(<double>[
        0,
        0,
        1,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
      ]);
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      canvas.drawColor(const ui.Color(0xff000000), ui.BlendMode.src);
      canvas.saveLayer(null, ui.Paint()..colorFilter = swapRedBlue);
      canvas.saveLayer(
        null,
        ui.Paint()..imageFilter = ui.ImageFilter.blur(sigmaX: 4, sigmaY: 4),
      );
      canvas.drawRect(
        const ui.Rect.fromLTWH(32, 32, 32, 32),
        ui.Paint()..color = const ui.Color(0xffff0000),
      );
      canvas.restore();
      canvas.restore();
      final picture = recorder.endRecording();
      final image = await picture.toImage(96, 96);
      try {
        final data = (await image.toByteData(
          format: ui.ImageByteFormat.rawRgba,
        ))!;
        List<int> pixel(int x) {
          final offset = (48 * 96 + x) * 4;
          return List<int>.generate(
            4,
            (index) => data.getUint8(offset + index),
          );
        }

        expect(pixel(48), <int>[0, 0, 255, 255]);
        expect(pixel(66)[0], 0);
        expect(pixel(66)[1], 0);
      expect(pixel(66)[2], 72);
        expect(pixel(66)[3], 255);
        expect(pixel(82), <int>[0, 0, 0, 255]);
      } finally {
        image.dispose();
        picture.dispose();
      }
    },
  );
}
