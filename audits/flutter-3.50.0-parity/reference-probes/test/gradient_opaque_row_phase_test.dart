import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Compare opaque gradient color across equal horizontal samples', (
    WidgetTester tester,
  ) async {
    final rows = await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      const area = ui.Rect.fromLTWH(0, 0, 64, 32);
      canvas.drawRect(area, ui.Paint()..color = const ui.Color(0xFF01579B));
      final shade = ui.Paint()
        ..shader = ui.Gradient.linear(
          const ui.Offset(4.5, 0),
          const ui.Offset(54.5, 0),
          [const ui.Color(0x001A237E), const ui.Color(0x661A237E)],
        );
      canvas.drawRect(const ui.Rect.fromLTWH(0, 0, 64, 16), shade);
      canvas.drawRect(
        const ui.Rect.fromLTWH(0, 16, 64, 16),
        ui.Paint()..color = const ui.Color(0x331A237E),
      );
      final picture = recorder.endRecording();
      try {
        final image = await picture.toImage(64, 32);
        try {
          final pixels = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          return [
            for (int y = 0; y < 32; y++)
              [
                for (int x = 0; x < 64; x++)
                  [
                    for (int c = 0; c < 4; c++)
                      pixels.getUint8((64 * y + x) * 4 + c),
                  ],
              ],
          ];
        } finally {
          image.dispose();
        }
      } finally {
        picture.dispose();
      }
    });
    expect(rows, isNotNull);
    final values = rows!;
    expect(values[0][0], [1, 87, 155, 255]);
    expect(
      values.expand((row) => row).map((color) => color[3]),
      everyElement(255),
    );
    for (int y = 0; y < 32; y++) {
      for (int x = 0; x < 64; x++) {
        if (y >= 16) {
          expect(values[y][x], [6, 77, 149, 255]);
          continue;
        }
        final phase = y ^ x;
        final rank =
            ((phase & 1) << 5) |
            ((x & 1) << 4) |
            ((phase & 2) << 2) |
            ((x & 2) << 1) |
            ((phase & 4) >> 1) |
            ((x & 4) >> 2);
        final add = (rank - 31.5) / 64;
        final alpha = ((x - 4) / 50).clamp(0.0, 1.0) * 102 / 255;
        int mix(int src, int dst) =>
            ((src * alpha + add).clamp(0.0, 255 * alpha) + dst * (1 - alpha))
                .round();
        expect(values[y][x], [
          mix(26, 1),
          mix(35, 87),
          mix(126, 155),
          255,
        ], reason: 'gradient pixel $x, $y');
      }
    }
    File('gradient-opaque-row-phase.json')
        .writeAsStringSync(jsonEncode(values));
  });
}
