import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<ByteData> raster(double inset, int width, int height) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(
    recorder,
    ui.Rect.fromLTWH(0, 0, width.toDouble(), height.toDouble()),
  )..translate(inset, inset);
  const rect = ui.Rect.fromLTWH(0, 0, 800, 600);
  final path = ui.Path()
    ..addRect(rect)
    ..addPolygon([rect.topRight, rect.bottomLeft], false)
    ..addPolygon([rect.topLeft, rect.bottomRight], false);
  canvas.drawPath(
    path,
    ui.Paint()
      ..color = const ui.Color(0xff455a64)
      ..style = ui.PaintingStyle.stroke
      ..strokeWidth = 2,
  );
  final picture = recorder.endRecording();
  final image = await picture.toImage(width, height);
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
  test('Translated blur source keeps the same clipped stroke', () async {
    const tightWidth = 760;
    const tightHeight = 560;
    final tight = await raster(1, tightWidth, tightHeight);
    for (final (x, y, rgba) in [
      (39, 30, 0x455a65f1),
      (759, 30, 0x48586820),
      (759, 31, 0x455a64f5),
      (757, 32, 0x465a64a5),
      (754, 34, 0x455a6560),
    ]) {
      expect(tight.getUint32(4 * (y * tightWidth + x)), rgba);
    }
    for (final (inset, margin) in [(50.0, 49), (59.0, 58)]) {
      final width = tightWidth + margin;
      final height = tightHeight + margin;
      final expanded = await raster(inset, width, height);
      for (var y = 0; y < tightHeight; y++) {
        for (var x = 0; x < tightWidth; x++) {
          final small = tight.getUint32(4 * (y * tightWidth + x));
          final large = expanded.getUint32(
            4 * ((y + margin) * width + x + margin),
          );
          if (small != large) {
            fail('Rebasing the clip changed the pixel at ($x, $y)');
          }
        }
      }
    }
    final output = Platform.environment['INCULAR_OFFSET_BLUR_SOURCE_PATH'];
    if (output != null) {
      File(output).writeAsBytesSync(
        tight.buffer.asUint8List(tight.offsetInBytes, tight.lengthInBytes),
      );
    }
  });
}
