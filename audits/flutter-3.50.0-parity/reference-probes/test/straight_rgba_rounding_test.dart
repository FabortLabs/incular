import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Read back all premultiplied and straight unorm8 channels', (
    WidgetTester tester,
  ) async {
    await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      final paint = ui.Paint()
        ..blendMode = ui.BlendMode.src
        ..isAntiAlias = false;
      for (var alpha = 1; alpha < 255; alpha++) {
        for (var value = 0; value < 256; value++) {
          paint.color = ui.Color.fromARGB(alpha, value, value, value);
          canvas.drawRect(
            ui.Rect.fromLTWH(value.toDouble(), alpha.toDouble() - 1, 1, 1),
            paint,
          );
        }
      }
      final picture = recorder.endRecording();
      try {
        final image = await picture.toImage(256, 254);
        try {
          for (final (name, format) in [
            ('premul', ui.ImageByteFormat.rawRgba),
            ('straight', ui.ImageByteFormat.rawStraightRgba),
          ]) {
            final raw = (await image.toByteData(format: format))!;
            expect(raw.lengthInBytes, 256 * 254 * 4);
            expect(raw.getUint8(3), 1);
            expect(raw.getUint8((60 - 1) * 256 * 4 + 3), 60);
            File('straight-rgba-rounding-$name.rgba').writeAsBytesSync(
              raw.buffer.asUint8List(raw.offsetInBytes, raw.lengthInBytes),
            );
          }
        } finally {
          image.dispose();
        }
      } finally {
        picture.dispose();
      }
      return true;
    });
  });
}
