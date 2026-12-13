import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Isolated logo shade over clear and opaque blue', (
    WidgetTester tester,
  ) async {
    await tester.runAsync(() async {
      for (final (name, opaque, mask) in [
        ('clear', false, false),
        ('opaque', true, false),
        ('mask', false, true),
      ]) {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder);
        if (opaque) {
          canvas.drawColor(const ui.Color(0xFF01579B), ui.BlendMode.src);
        }
        canvas
          ..translate(100, 0)
          ..scale(600 / 202)
          ..translate(18, 0);
        final shade = ui.Path()
          ..moveTo(79.5, 170.7)
          ..lineTo(120.9, 156.4)
          ..lineTo(107.4, 142.8)
          ..close();
        final paint = ui.Paint()..color = const ui.Color(0xFFFFFFFF);
        if (!mask) {
          paint.shader = ui.Gradient.linear(
            const ui.Offset(125.1715, 152.2773),
            const ui.Offset(80.8297, 158.5341),
            [const ui.Color(0x001A237E), const ui.Color(0x661A237E)],
          );
        }
        canvas.drawPath(shade, paint);
        final picture = recorder.endRecording();
        try {
          final image = await picture.toImage(800, 600);
          try {
            final raw = (await image.toByteData(
              format: ui.ImageByteFormat.rawStraightRgba,
            ))!;
            final data = raw.buffer.asUint8List(
              raw.offsetInBytes,
              raw.lengthInBytes,
            );
            expect(raw.getUint8(3), opaque ? 255 : 0);
            expect(
              raw.getUint8((800 * 466 + 460) * 4 + 3),
              opaque ? 255 : greaterThan(10),
            );
            File('logo-shade-$name.rgba').writeAsBytesSync(data);
          } finally {
            image.dispose();
          }
        } finally {
          picture.dispose();
        }
      }
      return true;
    });
  });
}
