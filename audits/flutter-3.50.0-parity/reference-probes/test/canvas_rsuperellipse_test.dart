import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

final shape = ui.RSuperellipse.fromRectAndCorners(
  const ui.Rect.fromLTWH(4, 5, 40, 28),
  topLeft: const ui.Radius.elliptical(16, 12),
  topRight: const ui.Radius.elliptical(3, 6),
  bottomRight: const ui.Radius.elliptical(13, 10),
  bottomLeft: const ui.Radius.elliptical(0, 0),
);
const color = ui.Color(0xff2176e2);

enum Geometry { typed, path, roundedFallback }

Future<Uint8List> render(int mode, Geometry geometry) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  final path = ui.Path()..addRSuperellipse(shape);
  final rounded = ui.RRect.fromRectAndCorners(
    shape.outerRect,
    topLeft: shape.tlRadius,
    topRight: shape.trRadius,
    bottomRight: shape.brRadius,
    bottomLeft: shape.blRadius,
  );
  if (mode < 2) {
    final paint = ui.Paint()..color = color;
    if (mode == 1) {
      paint
        ..style = ui.PaintingStyle.stroke
        ..strokeWidth = 2;
    }
    switch (geometry) {
      case Geometry.typed:
        canvas.drawRSuperellipse(shape, paint);
      case Geometry.path:
        canvas.drawPath(path, paint);
      case Geometry.roundedFallback:
        canvas.drawRRect(rounded, paint);
    }
  } else {
    canvas.save();
    switch (geometry) {
      case Geometry.typed:
        if (mode == 2) {
          canvas.clipRSuperellipse(shape);
        } else {
          canvas.clipRSuperellipse(shape, doAntiAlias: false);
        }
      case Geometry.path:
        canvas.clipPath(path, doAntiAlias: mode == 2);
      case Geometry.roundedFallback:
        canvas.clipRRect(rounded, doAntiAlias: mode == 2);
    }
    canvas.translate(999, 999);
    canvas.drawColor(color, ui.BlendMode.src);
    canvas.restore();
  }
  final picture = recorder.endRecording();
  final image = await picture.toImage(48, 38);
  final rgba = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!
      .buffer
      .asUint8List();
  image.dispose();
  picture.dispose();
  return rgba;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  for (final (mode, name) in [
    (0, 'fill'),
    (1, 'stroke'),
    (2, 'soft clip'),
    (3, 'hard clip'),
  ]) {
    test(
      'Raster source for independent rounded-superellipse corners in Canvas $name',
      () async {
        final typed = await render(mode, Geometry.typed);
        final path = await render(mode, Geometry.path);
        if (mode == 1) {
          expect(typed, path);
        } else {
          expect(typed, await render(mode, Geometry.roundedFallback));
          var differences = 0;
          for (var i = 0; i < typed.length; i += 4) {
            if (typed[i + 3] != path[i + 3]) {
              differences++;
            }
          }
          expect(differences, [74, 0, 68, 6][mode]);
        }
        List<int> at(int x, int y) {
          final i = 4 * (y * 48 + x);
          return typed.sublist(i, i + 4);
        }

        expect(at(1, 1), [0, 0, 0, 0]);
        expect(at(5, 6), [0, 0, 0, 0]); // Upper-left corner is cut away.
        if (mode == 1) {
          expect(at(24, 5), [33, 118, 226, 255]);
          expect(at(24, 18), [0, 0, 0, 0]);
        } else {
          expect(at(5, 31), [33, 118, 226, 255]); // Lower left is square.
          expect(at(24, 18), [33, 118, 226, 255]);
        }
      },
    );
  }
}
