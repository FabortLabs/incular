import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Capture a diagonal butt stroke and its filled geometric outline', () async {
    final output = Platform.environment['INCULAR_DIAGONAL_STROKE_DIR'];
    const p = .018;
    const dx = 6.0;
    const dy = 9.25;
    for (final (scale, projected, reflected) in [
      (1, false, false),
      (1, true, false),
      (2, false, false),
      (2, true, false),
      (1, false, true),
      (1, true, true),
      (2, false, true),
      (2, true, true),
    ]) {
      final start = ui.Offset(10, reflected ? 33 : 9);
      final end = ui.Offset(52, reflected ? 9 : 33);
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
            final expected = switch ((scale, projected, reflected)) {
              (1, false, false) => [
                (10, 8, 126),
                (11, 8, 47),
                (9, 9, 65),
                (10, 10, 82),
                (13, 10, 242),
                (52, 33, 0),
              ],
              (1, true, false) => [
                (14, 16, 24),
                (15, 16, 137),
                (16, 17, 238),
                (18, 17, 6),
                (14, 18, 12),
                (23, 23, 0),
              ],
              (2, false, false) => [
                (20, 16, 41),
                (20, 17, 184),
                (20, 20, 155),
                (21, 21, 47),
                (22, 17, 221),
                (22, 16, 0),
              ],
              (2, true, false) => [
                (30, 32, 22),
                (29, 36, 12),
                (32, 34, 242),
                (75, 57, 106),
                (76, 57, 4),
                (46, 46, 0),
              ],
              (1, false, true) => [
                (50, 8, 47),
                (41, 13, 22),
                (43, 15, 7),
                (26, 22, 118),
                (22, 27, 7),
                (11, 33, 47),
              ],
              (1, true, true) => [
                (49, 16, 66),
                (41, 19, 136),
                (42, 20, 103),
                (25, 24, 22),
                (25, 26, 7),
                (12, 30, 26),
              ],
              (2, false, true) => [
                (102, 16, 119),
                (95, 25, 47),
                (84, 31, 118),
                (60, 44, 253),
                (43, 55, 7),
                (21, 67, 119),
              ],
              (2, true, true) => [
                (101, 32, 22),
                (86, 38, 247),
                (80, 41, 254),
                (61, 48, 102),
                (42, 54, 181),
                (26, 60, 12),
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
            if (projected && reflected && scale == 2) {
              expect(rgba[(60 * 128 + 25) * 4 + 3], 91);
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
              final direction = reflected ? '_reflected' : '';
              File(
                '$output/flutter_${placement}_$geometry$suffix$direction.rgba',
              ).writeAsBytesSync(rgba);
            }
          } finally {
            image.dispose();
          }
        } finally {
          picture.dispose();
        }
      }
    }
  });
}
