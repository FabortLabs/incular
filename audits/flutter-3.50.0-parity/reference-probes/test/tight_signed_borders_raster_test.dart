import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('signed border contours survive real paint on tight boxes', (
    tester,
  ) async {
    const red = Color(0xFFFF0000);
    const edge = LinearBorderEdge();
    const line = LinearBorder(
      side: BorderSide(width: 8, color: red),
      start: edge,
      top: edge,
      bottom: edge,
    );
    const star = StarBorder(
      points: 4,
      squash: 1,
      side: BorderSide(width: 20, color: red),
    );
    for (final (border, box, direction, points) in [
      (
        line,
        const Rect.fromLTWH(0, 0, 30, 10),
        TextDirection.ltr,
        [
          (4, 4, false),
          (28, 20, true),
          (49, 20, false),
          (38, 26, true),
          (38, 32, true),
          (38, 36, false),
        ],
      ),
      (
        line,
        const Rect.fromLTWH(0, 0, 30, 10),
        TextDirection.rtl,
        [
          (4, 4, false),
          (28, 20, false),
          (49, 20, true),
          (38, 26, true),
          (38, 32, true),
          (38, 36, false),
        ],
      ),
      (
        star,
        const Rect.fromLTWH(0, 0, 10, 10),
        TextDirection.ltr,
        [
          (4, 4, false),
          (29, 17, true),
          (29, 29, true),
          (29, 41, true),
          (51, 51, false),
        ],
      ),
    ]) {
      final bytes = (await tester.runAsync(() async {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder)..translate(24, 24);
        border.paint(canvas, box, textDirection: direction);
        final picture = recorder.endRecording();
        final image = await picture.toImage(64, 64);
        final pixels = (await image.toByteData(
          format: ui.ImageByteFormat.rawRgba,
        ))!;
        final bytes = pixels.buffer.asUint8List().toList();
        image.dispose();
        picture.dispose();
        return bytes;
      }))!;
      for (final (x, y, visible) in points) {
        final start = (y * 64 + x) * 4;
        expect(
          bytes.sublist(start, start + 4),
          visible ? [255, 0, 0, 255] : [0, 0, 0, 0],
          reason: '${border.runtimeType} $direction at ($x,$y)',
        );
      }
    }
  });
}
