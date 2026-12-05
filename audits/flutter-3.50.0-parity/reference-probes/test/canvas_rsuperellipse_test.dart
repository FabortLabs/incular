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

Future<Uint8List> render(
  int mode,
  Geometry geometry, {
  ui.RSuperellipse? overrideShape,
}) async {
  final input = overrideShape ?? shape;
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  final path = ui.Path()..addRSuperellipse(input);
  final rounded = ui.RRect.fromRectAndCorners(
    input.outerRect,
    topLeft: input.tlRadius,
    topRight: input.trRadius,
    bottomRight: input.brRadius,
    bottomLeft: input.blRadius,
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
        canvas.drawRSuperellipse(input, paint);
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
          canvas.clipRSuperellipse(input);
        } else {
          canvas.clipRSuperellipse(input, doAntiAlias: false);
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

  for (final (name, input) in [
    (
      'rectangle with flat corners',
      ui.RSuperellipse.fromRectAndCorners(
        shape.outerRect,
        topLeft: const ui.Radius.elliptical(40, 0),
        bottomRight: const ui.Radius.elliptical(0, 28),
      ),
    ),
    (
      'oval with oversized uniform radii',
      ui.RSuperellipse.fromRectXY(shape.outerRect, 40, 28),
    ),
  ]) {
    test(
      'a rounded superellipse that is a $name keeps that primitive raster',
      () async {
        for (var mode = 0; mode < 4; mode++) {
          expect(
            await render(mode, Geometry.typed, overrideShape: input),
            await render(mode, Geometry.roundedFallback, overrideShape: input),
            reason: '$name, drawing mode $mode',
          );
        }
      },
    );
  }
}
