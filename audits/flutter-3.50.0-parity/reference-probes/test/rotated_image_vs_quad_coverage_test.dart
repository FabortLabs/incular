import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('Solid image and solid rectangular paint share affine alpha', (
    tester,
  ) async {
    final dir = Platform.environment['INCULAR_IMAGE_QUAD_CROP_DIR'];
    if (dir != null) Directory(dir).createSync(recursive: true);
    final results = await tester.runAsync(() async {
      const color = ui.Color(0xff0000ff);
      final recorder = ui.PictureRecorder();
      ui.Canvas(recorder).drawColor(color, ui.BlendMode.src);
      final fill = recorder.endRecording();
      final source = await fill.toImage(100, 100);
      fill.dispose();

      Future<Uint8List> capture(
        double side,
        double degrees,
        bool asImage, {
        required bool antialias,
        bool asPath = false,
        double scale = 1,
        double shiftX = 0,
        double shiftY = 0,
        double shear = 0,
      }) async {
        final recording = ui.PictureRecorder();
        final canvas = ui.Canvas(recording)..scale(scale);
        final rect = ui.Rect.fromCenter(
          center: ui.Offset.zero,
          width: side,
          height: side,
        );
        final paint = ui.Paint()
          ..color = color
          ..isAntiAlias = antialias;
        canvas.translate(80 + shiftX, 80 + shiftY);
        canvas.rotate(degrees * math.pi / 180);
        if (shear != 0) {
          canvas.skew(shear, 0);
        }
        if (asImage) {
          canvas.drawImageRect(
            source,
            const ui.Rect.fromLTWH(0, 0, 100, 100),
            rect,
            paint,
          );
        } else if (asPath) {
          final path = ui.Path()
            ..moveTo(rect.left, rect.top)
            ..lineTo(rect.right, rect.top)
            ..lineTo(rect.right, rect.bottom)
            ..lineTo(rect.left, rect.bottom)
            ..close();
          canvas.drawPath(path, paint);
        } else {
          canvas.drawRect(rect, paint);
        }
        final picture = recording.endRecording();
        final physical = (160 * scale).round();
        final raster = await picture.toImage(physical, physical);
        try {
          final raw = (await raster.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          final alpha = Uint8List(physical * physical);
          for (var i = 0; i < alpha.length; i++) {
            final rgba = raw.getUint32(i * 4);
            alpha[i] = rgba & 0xff;
            expect(rgba >> 8, alpha[i] == 0 ? 0 : 0x0000ff);
          }
          return alpha;
        } finally {
          raster.dispose();
          picture.dispose();
        }
      }

      try {
        final comparisons = <String, (Uint8List, Uint8List, Uint8List)>{};
        for (final (label, side, angle, x, y, shear) in [
          ('shallow', 100.0, 1.0, 0.0, 0.0, 0.0),
          ('negative', 100.0, -1.0, 0.0, 0.0, 0.0),
          ('diagonal', 19.0, 45.0, 0.0, 0.0, 0.0),
          ('shifted', 42.0, 17.0, 0.25, 0.375, 0.0),
          ('sheared', 28.0, 0.0, 0.125, 0.625, -0.375),
        ]) {
          for (final (aa, scale) in [
            (true, 1.0),
            (false, 1.0),
            if (side < 100) (true, 2.0),
            if (side < 100) (false, 2.0),
          ]) {
            final image = await capture(
              side,
              angle,
              true,
              antialias: aa,
              scale: scale,
              shiftX: x,
              shiftY: y,
              shear: shear,
            );
            final quad = await capture(
              side,
              angle,
              false,
              antialias: aa,
              scale: scale,
              shiftX: x,
              shiftY: y,
              shear: shear,
            );
            final path = await capture(
              side,
              angle,
              false,
              antialias: aa,
              scale: scale,
              asPath: true,
              shiftX: x,
              shiftY: y,
              shear: shear,
            );
            final key =
                '${aa ? label : '$label-hard'}${scale == 2 ? '-2x' : ''}';
            if (dir != null) {
              File('$dir/$key.alpha8').writeAsBytesSync(image);
            }
            comparisons[key] = (image, quad, path);
          }
        }
        return comparisons;
      } finally {
        source.dispose();
      }
    });
    for (final MapEntry(key: label, value: (image, quad, path))
        in results!.entries) {
      final differences = [
        for (var i = 0; i < image.length; i++)
          if (image[i] != quad[i] || image[i] != path[i]) i,
      ];
      expect(differences, isEmpty, reason: label);
    }
  });
}
