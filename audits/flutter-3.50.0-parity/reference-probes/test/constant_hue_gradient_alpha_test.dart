import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final ratio in [1, 2]) {
    for (final rotated in [false, true]) {
      testWidgets('Constant hue alpha at ${ratio}x (rotated: $rotated)', (
        tester,
      ) async {
        final rows = await tester.runAsync(() async {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder)..scale(ratio.toDouble());
          if (rotated) {
            canvas.translate(16, 0);
            canvas.rotate(math.pi / 2);
          }
          final shade = ui.Paint()
            ..shader = ui.Gradient.linear(
              const ui.Offset(4.5, 0),
              const ui.Offset(54.5, 0),
              [const ui.Color(0x001A237E), const ui.Color(0x661A237E)],
            );
          canvas.drawRect(const ui.Rect.fromLTWH(0, 0, 60, 8), shade);
          canvas.drawRect(
            const ui.Rect.fromLTWH(0, 8, 60, 8),
            ui.Paint()..color = const ui.Color(0xFF01579B),
          );
          canvas.drawRect(const ui.Rect.fromLTWH(0, 8, 60, 8), shade);
          final picture = recorder.endRecording();
          try {
            final image = await picture.toImage(
              (rotated ? 16 : 60) * ratio,
              (rotated ? 60 : 16) * ratio,
            );
            try {
              final raw = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              return [
                for (final logicalY in [4, 12])
                  [
                    for (var x = 0; x < 60 * ratio; x++)
                      raw.getUint8(
                        (rotated
                                    ? image.width * x +
                                          (16 - logicalY) * ratio -
                                          1
                                    : image.width * logicalY * ratio + x) *
                                4 +
                            3,
                      ),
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
        final expected = [
          for (var x = 0; x < 60 * ratio; x++)
            ((((x + .5) / ratio - 4.5) / 50).clamp(0.0, 1.0) * 102).round(),
        ];
        expect(rows!.first, expected);
        expect(rows.last, everyElement(255));
      });
    }
  }
}
