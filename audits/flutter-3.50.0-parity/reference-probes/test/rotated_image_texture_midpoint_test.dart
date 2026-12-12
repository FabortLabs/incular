import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Rotated geometric coverage does not choose midpoint texels', () async {
    final recording = ui.PictureRecorder();
    final sourceCanvas = ui.Canvas(recording);
    sourceCanvas.drawRect(
      const ui.Rect.fromLTWH(0, 0, 1, 1),
      ui.Paint()..color = const ui.Color(0xffff0000),
    );
    sourceCanvas.drawRect(
      const ui.Rect.fromLTWH(1, 0, 1, 1),
      ui.Paint()..color = const ui.Color(0xff0000ff),
    );
    final sourcePicture = recording.endRecording();
    final source = await sourcePicture.toImage(2, 1);
    sourcePicture.dispose();
    try {
      for (final angle in [0, 1, 17, 45, -17]) {
        for (final aa in [false, true]) {
          for (final quality in [ui.FilterQuality.none, ui.FilterQuality.low]) {
            final output = ui.PictureRecorder();
            final canvas = ui.Canvas(output);
            canvas.translate(16.5, 16.5);
            canvas.rotate(angle * math.pi / 180);
            canvas.drawImageRect(
              source,
              const ui.Rect.fromLTWH(0, 0, 2, 1),
              const ui.Rect.fromLTWH(-8, -4, 16, 8),
              ui.Paint()
                ..isAntiAlias = aa
                ..filterQuality = quality,
            );
            final picture = output.endRecording();
            final image = await picture.toImage(32, 32);
            try {
              final raw = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              final values = [
                for (final x in [15, 16, 17]) raw.getUint32((16 * 32 + x) * 4),
              ];
              // These centers are interior: the texture midpoint is
              // independent of antialiasing the destination boundary.
              final (red, blue) = switch (angle.abs()) {
                45 => (150, 105),
                17 => (158, 97),
                _ => (159, 96),
              };
              expect(
                values,
                quality == ui.FilterQuality.none
                    ? [0xff0000ff, 0xff0000ff, 0x0000ffff]
                    : [
                        red << 24 | blue << 8 | 255,
                        0x800080ff,
                        blue << 24 | red << 8 | 255,
                      ],
                reason: '$angle degrees, AA=$aa, ${quality.name}',
              );
            } finally {
              image.dispose();
              picture.dispose();
            }
          }
        }
      }
    } finally {
      source.dispose();
    }
  });
}
