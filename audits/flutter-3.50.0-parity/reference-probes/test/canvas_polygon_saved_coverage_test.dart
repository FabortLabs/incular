import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<ByteData> capture(double radians, bool red, bool isolate) async {
  final shape = ui.Path()
    ..moveTo(11.25, 12)
    ..lineTo(54.5, 14.5)
    ..lineTo(61, 35.25)
    ..lineTo(26.5, 48)
    ..close();
  const field = ui.Rect.fromLTWH(0, 0, 72, 58);
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)
    ..translate(46, 48)
    ..rotate(radians)
    ..translate(-32, -28)
    ..clipPath(shape);
  if (isolate) canvas.saveLayer(shape.getBounds(), ui.Paint());
  if (red) {
    canvas.drawRect(field, ui.Paint()..color = const ui.Color(0xffff0000));
  }
  canvas.drawRect(field, ui.Paint()..color = const ui.Color(0xffffffff));
  if (isolate) canvas.restore();
  final picture = recorder.endRecording();
  final image = await picture.toImage(128, 112);
  try {
    return (await image.toByteData(
      format: ui.ImageByteFormat.rawStraightRgba,
    ))!;
  } finally {
    image.dispose();
    picture.dispose();
  }
}

void main() {
  for (final radians in [0.0, 0.48]) {
    testWidgets('A saved polygon applies coverage once at $radians radians', (
      tester,
    ) async {
      final images = (await tester.runAsync(
        () async => (
          await capture(radians, true, false),
          await capture(radians, true, true),
          await capture(radians, false, false),
        ),
      ))!;
      final (each, saved, one) = images;
      var soft = 0;
      var redFringe = 0;
      for (var i = 0; i < saved.lengthInBytes; i += 4) {
        final alpha = saved.getUint8(i + 3);
        expect(alpha, one.getUint8(i + 3));
        if (alpha == 0 || alpha == 255) continue;
        soft++;
        expect(saved.getUint8(i), 255);
        expect(saved.getUint8(i + 1), 255);
        expect(saved.getUint8(i + 2), 255);
        if (each.getUint8(i) > each.getUint8(i + 1)) redFringe++;
      }
      expect(soft, greaterThan(25));
      expect(redFringe, greaterThan(15));
    });
  }
}
