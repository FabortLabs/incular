import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('One opaque horizontal stroke under perspective', () async {
    final recorder = ui.PictureRecorder();
    final canvas = ui.Canvas(recorder);
    const perspective = 0.018;
    const dx = 6.0;
    const dy = 9.25;
    canvas.transform(
      Float64List.fromList([
        1,
        0,
        0,
        0,
        dx * perspective,
        1 + dy * perspective,
        0,
        perspective,
        0,
        0,
        1,
        0,
        dx,
        dy,
        0,
        1,
      ]),
    );
    final path = ui.Path()
      ..moveTo(0, 20)
      ..lineTo(60, 20);
    canvas.drawPath(
      path,
      ui.Paint()
        ..color = const ui.Color(0xff000000)
        ..style = ui.PaintingStyle.stroke
        ..strokeWidth = 2,
    );

    final picture = recorder.endRecording();
    final image = await picture.toImage(64, 48);
    final rgba = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
    final rows = [
      for (final y in [21, 22, 23, 24, 25, 26])
        [
          for (final x in [20, 30, 40]) rgba.getUint8((y * 64 + x) * 4 + 3),
        ],
    ];
    // The center samples all cross the same horizontal projected edges.
    for (final row in rows) {
      expect(row, everyElement(row.first));
    }
    expect(rows.map((row) => row.first), [0, 0, 128, 128, 0, 0]);
    // Capture the subpixel edge coverage, rather than just the bounds.
    // ignore: avoid_print
    print('projected stroke alpha: $rows');
    image.dispose();
    picture.dispose();
  });
}
