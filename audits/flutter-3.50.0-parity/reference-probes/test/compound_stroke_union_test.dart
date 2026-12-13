import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  const bounds = ui.Rect.fromLTRB(10, 9, 52, 33);
  const width = 2.0;
  ui.Path outline(ui.Offset a, ui.Offset b) {
    final d = b - a;
    final normal = ui.Offset(-d.dy, d.dx) * (width / (2 * d.distance));
    return ui.Path()
      ..addPolygon([a - normal, b - normal, b + normal, a + normal], true);
  }

  test(
    'Capture the compound stroke and filled union in the same placement',
    () async {
      final stroke = ui.Path()
        ..addRect(bounds)
        ..addPolygon([bounds.topRight, bounds.bottomLeft], false)
        ..addPolygon([bounds.topLeft, bounds.bottomRight], false);
      final separateStrokes = [
        ui.Path()..addRect(bounds),
        ui.Path()..addPolygon([bounds.topRight, bounds.bottomLeft], false),
        ui.Path()..addPolygon([bounds.topLeft, bounds.bottomRight], false),
      ];
      final ring = ui.Path.combine(
        ui.PathOperation.difference,
        ui.Path()..addRect(bounds.inflate(width / 2)),
        ui.Path()..addRect(bounds.deflate(width / 2)),
      );
      final withFirst = ui.Path.combine(
        ui.PathOperation.union,
        ring,
        outline(bounds.topRight, bounds.bottomLeft),
      );
      final union = ui.Path.combine(
        ui.PathOperation.union,
        withFirst,
        outline(bounds.topLeft, bounds.bottomRight),
      );
      final inner = bounds.deflate(width / 2);
      final nonzero = ui.Path()
        ..addRect(bounds.inflate(width / 2))
        ..addPolygon([
          inner.topLeft,
          inner.bottomLeft,
          inner.bottomRight,
          inner.topRight,
        ], true)
        ..addPath(outline(bounds.topRight, bounds.bottomLeft), ui.Offset.zero)
        ..addPath(outline(bounds.topLeft, bounds.bottomRight), ui.Offset.zero);
      final output = Platform.environment['INCULAR_COMPOUND_UNION_DIR'];
      const p = .018;
      const dx = 6.0;
      const dy = 9.25;
      final matrix = Float64List.fromList([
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
      ]);
      final preprojected = nonzero.transform(matrix);
      for (final projected in [false, true]) {
        Uint8List? original;
        Uint8List? projectedOutline;
        for (final (geometry, shape) in [
          ('stroke', stroke),
          ('union', union),
          ('nonzero', nonzero),
          ('separate', stroke),
          if (projected) ('preprojected', preprojected),
        ]) {
          final filled = geometry != 'stroke' && geometry != 'separate';
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder);
          if (projected && geometry != 'preprojected') {
            canvas.transform(matrix);
          }
          final paint = ui.Paint()
            ..style = filled ? ui.PaintingStyle.fill : ui.PaintingStyle.stroke
            ..strokeWidth = width;
          if (geometry == 'separate') {
            for (final part in separateStrokes) {
              canvas.drawPath(part, paint);
            }
          } else {
            canvas.drawPath(shape, paint);
          }
          final picture = recorder.endRecording();
          try {
            final image = await picture.toImage(64, 48);
            try {
              final bytes = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              final rgba = bytes.buffer.asUint8List(
                bytes.offsetInBytes,
                bytes.lengthInBytes,
              );
              expect(rgba[3], 0);
              final occlusion = projected ? (16, 17) : (31, 20);
              expect(
                rgba[(occlusion.$2 * 64 + occlusion.$1) * 4 + 3],
                projected && geometry == 'separate' ? 251 : 255,
              );
              if (projected && geometry == 'nonzero') {
                projectedOutline = Uint8List.fromList(rgba);
              }
              if (geometry == 'preprojected') {
                expect(rgba, orderedEquals(projectedOutline!));
                expect(rgba[(28 * 64 + 38) * 4 + 3], 9);
              }
              if (geometry == 'stroke') {
                original = Uint8List.fromList(rgba);
              } else if (!projected && geometry == 'nonzero') {
                expect(rgba, orderedEquals(original!));
              } else if (geometry != 'separate' && geometry != 'preprojected') {
                final (x, y, strokeAlpha, fillAlpha) = switch ((
                  projected,
                  geometry,
                )) {
                  (false, 'union') => (17, 11, 0, 5),
                  (true, 'union') => (22, 25, 18, 5),
                  _ => (38, 28, 0, 9),
                };
                final index = (y * 64 + x) * 4 + 3;
                expect(original![index], strokeAlpha);
                expect(rgba[index], fillAlpha);
              }
              if (output != null) {
                final placement = projected ? 'projected' : 'flat';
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
