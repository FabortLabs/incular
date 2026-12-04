import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'Capture a diagonal butt stroke and its filled geometric outline',
    () async {
      final output = Platform.environment['INCULAR_DIAGONAL_STROKE_DIR'];
      const start = ui.Offset(10, 9);
      const end = ui.Offset(52, 33);
      final delta = end - start;
      final normal =
          ui.Offset(-delta.dy, delta.dx) /
          math.sqrt(delta.dx * delta.dx + delta.dy * delta.dy);
      final strokePath = ui.Path()
        ..moveTo(start.dx, start.dy)
        ..lineTo(end.dx, end.dy);
      final outlinePath = ui.Path()
        ..addPolygon([
          start + normal,
          end + normal,
          end - normal,
          start - normal,
        ], true);
      const p = .018;
      const dx = 6.0;
      const dy = 9.25;
      for (final (scale, projected) in [
        (1, false),
        (1, true),
        (2, false),
        (2, true),
      ]) {
        Uint8List? outline;
        for (final stroke in [false, true]) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder)..scale(scale.toDouble());
          if (projected) {
            canvas.transform(
              Float64List.fromList([
                1,
                0,
                0,
                0,
                dx * p,
                1 + dy * p,
                0,
                p,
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
          }
          canvas.drawPath(
            stroke ? strokePath : outlinePath,
            ui.Paint()
              ..style = stroke ? ui.PaintingStyle.stroke : ui.PaintingStyle.fill
              ..strokeWidth = 2,
          );
          final picture = recorder.endRecording();
          try {
            final image = await picture.toImage(64 * scale, 48 * scale);
            try {
              final data = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              final rgba = data.buffer.asUint8List(
                data.offsetInBytes,
                data.lengthInBytes,
              );
              expect(rgba[3], 0);
              expect(
                rgba
                    .skip(3)
                    .indexed
                    .any((sample) => sample.$1 % 4 == 0 && sample.$2 == 255),
                isTrue,
              );
              final expected = switch ((scale, projected)) {
                (1, false) => [
                  (10, 8, 126),
                  (11, 8, 47),
                  (9, 9, 65),
                  (10, 10, 82),
                  (13, 10, 242),
                  (52, 33, 0),
                ],
                (1, true) => [
                  (14, 16, 24),
                  (15, 16, 137),
                  (16, 17, 238),
                  (18, 17, 6),
                  (14, 18, 12),
                  (23, 23, 0),
                ],
                (2, false) => [
                  (20, 16, 41),
                  (20, 17, 184),
                  (20, 20, 155),
                  (21, 21, 47),
                  (22, 17, 221),
                  (22, 16, 0),
                ],
                (2, true) => [
                  (30, 32, 22),
                  (29, 36, 12),
                  (32, 34, 242),
                  (75, 57, 106),
                  (76, 57, 4),
                  (46, 46, 0),
                ],
                _ => throw StateError('Unexpected device scale: $scale'),
              };
              for (final (x, y, alpha) in expected) {
                expect(
                  rgba[(y * 64 * scale + x) * 4 + 3],
                  alpha,
                  reason: 'pixel ($x, $y)',
                );
              }
              if (stroke) {
                expect(rgba, orderedEquals(outline!));
              } else {
                outline = Uint8List.fromList(rgba);
              }
              if (output != null) {
                final placement = projected ? 'projected' : 'flat';
                final geometry = stroke ? 'stroke' : 'outline';
                final suffix = scale == 1 ? '' : '_2x';
                File('$output/flutter_${placement}_$geometry$suffix.rgba')
                    .writeAsBytesSync(rgba);
              }
            } finally {
              image.dispose();
            }
          } finally {
            picture.dispose();
          }
        }
      }
    },
  );
}
