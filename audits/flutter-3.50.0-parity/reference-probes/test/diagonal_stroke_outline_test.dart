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
      for (final projected in [false, true]) {
        Uint8List? outline;
        for (final stroke in [false, true]) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder);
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
            final image = await picture.toImage(64, 48);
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
              final expected = projected
                  ? [
                      (14, 16, 24),
                      (15, 16, 137),
                      (16, 17, 238),
                      (18, 17, 6),
                      (14, 18, 12),
                      (23, 23, 0),
                    ]
                  : [
                      (10, 8, 126),
                      (11, 8, 47),
                      (9, 9, 65),
                      (10, 10, 82),
                      (13, 10, 242),
                      (52, 33, 0),
                    ];
              for (final (x, y, alpha) in expected) {
                expect(
                  rgba[(y * 64 + x) * 4 + 3],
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
                File('$output/flutter_${placement}_$geometry.rgba')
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
