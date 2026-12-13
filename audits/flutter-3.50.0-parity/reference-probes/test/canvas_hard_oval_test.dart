import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> capture(
  double scale,
  double width,
  double height,
  double angle,
  double shear,
  bool path, {
  required bool clipped,
}) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)..scale(scale);
  if (clipped) {
    canvas.clipRect(const ui.Rect.fromLTRB(33, 23, 41, 39), doAntiAlias: false);
  }
  canvas
    ..translate(32.25, 31.625)
    ..rotate(angle * math.pi / 180)
    ..skew(shear, 0);
  final rect = ui.Rect.fromCenter(
    center: ui.Offset.zero,
    width: width,
    height: height,
  );
  final paint = ui.Paint()
    ..color = const ui.Color(0xff139de1)
    ..isAntiAlias = false;
  if (path) {
    canvas.drawPath(ui.Path()..addOval(rect), paint);
  } else {
    canvas.drawOval(rect, paint);
  }
  final picture = recorder.endRecording();
  final physical = (64 * scale).round();
  final image = await picture.toImage(physical, physical);
  try {
    final pixel = (await image.toByteData(
      format: ui.ImageByteFormat.rawStraightRgba,
    ))!;
    final result = Uint8List(physical * physical);
    for (var i = 0; i < result.length; i++) {
      final rgba = pixel.getUint32(4 * i);
      expect(rgba, anyOf(0, 0x139de1ff));
      result[i] = rgba & 255;
    }
    return result;
  } finally {
    image.dispose();
    picture.dispose();
  }
}

void main() {
  test(
    'Unfiltered hard ovals and oval paths share their binary masks',
    () async {
      final output = Platform.environment['INCULAR_HARD_OVAL_CROP_DIR'];
      if (output != null) Directory(output).createSync(recursive: true);
      for (final (name, scale, width, height, angle, shear) in [
        ('axis', 1.0, 26.5, 19.0, 0.0, 0.0),
        ('circle', 1.0, 25.5, 25.5, 0.0, 0.0),
        ('rotation', 1.0, 26.5, 19.0, 17.0, 0.0),
        ('shear', 1.0, 26.5, 19.0, 0.0, -0.375),
        ('rotation-2x', 2.0, 26.5, 19.0, -17.0, 0.0),
        ('clipped', 1.0, 26.5, 19.0, 17.0, 0.0),
      ]) {
        final clipped = name == 'clipped';
        final oval = await capture(
          scale,
          width,
          height,
          angle,
          shear,
          false,
          clipped: clipped,
        );
        final path = await capture(
          scale,
          width,
          height,
          angle,
          shear,
          true,
          clipped: clipped,
        );
        expect(oval, contains(255), reason: name);
        expect(oval, contains(0), reason: name);
        expect(path, oval, reason: name);
        if (output != null) File('$output/$name.alpha8').writeAsBytesSync(oval);
      }
    },
  );
}
