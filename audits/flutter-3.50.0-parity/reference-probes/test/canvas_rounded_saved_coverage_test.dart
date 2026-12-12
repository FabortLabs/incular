import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<ByteData> capture(double factor, bool red, bool isolate) async {
  const box = ui.Rect.fromLTWH(7.25, 8.75, 30, 22);
  final shape = ui.RRect.fromRectAndCorners(
    box,
    topLeft: const ui.Radius.circular(9),
    topRight: const ui.Radius.circular(2),
    bottomRight: const ui.Radius.circular(6),
    bottomLeft: const ui.Radius.circular(4),
  );
  const field = ui.Rect.fromLTWH(0, 0, 46, 40);
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)
    ..translate(9.25, 11.5)
    ..scale(factor)
    ..clipRRect(shape);
  if (isolate) canvas.saveLayer(box, ui.Paint());
  if (red) {
    canvas.drawRect(field, ui.Paint()..color = const ui.Color(0xffff0000));
  }
  canvas.drawRect(field, ui.Paint()..color = const ui.Color(0xffffffff));
  if (isolate) canvas.restore();
  final picture = recorder.endRecording();
  final image = await picture.toImage(96, 88);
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
  for (final factor in [1.0, 1.5]) {
    testWidgets('A saved rounded rectangle applies coverage once at $factor×', (
      tester,
    ) async {
      final images = (await tester.runAsync(
        () async => (
          await capture(factor, true, false),
          await capture(factor, true, true),
          await capture(factor, false, false),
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
      expect(redFringe, greaterThan(10));
    });
  }
}
