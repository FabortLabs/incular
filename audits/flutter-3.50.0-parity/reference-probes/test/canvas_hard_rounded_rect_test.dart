import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> capture(
  String name,
  double dpr,
  double scaleX,
  double scaleY,
  List<double> radii,
  bool asPath,
) async {
  final (x, y, angle, shear) = switch (name) {
    'rotation' => (24.25, 17.625, 17.0, 0.0),
    'shear' => (24.25, 17.625, 0.0, -0.375),
    'reflection' => (51.25, 12.625, 0.0, 0.0),
    'rotation-2x' => (18.25, 17.625, -17.0, 0.0),
    _ => (7.25, 8.625, 0.0, 0.0),
  };
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder)
    ..scale(dpr)
    ..translate(x, y)
    ..rotate(angle * math.pi / 180)
    ..skew(shear, 0)
    ..scale(scaleX, scaleY);
  final shape = ui.RRect.fromRectAndCorners(
    const ui.Rect.fromLTWH(0, 0, 35.25, 31.5),
    topLeft: ui.Radius.circular(radii[0]),
    topRight: ui.Radius.circular(radii[1]),
    bottomRight: ui.Radius.circular(radii[2]),
    bottomLeft: ui.Radius.circular(radii[3]),
  );
  final ink = ui.Paint()
    ..color = const ui.Color(0xff139de1)
    ..isAntiAlias = false;
  if (asPath) {
    canvas.drawPath(ui.Path()..addRRect(shape), ink);
  } else {
    canvas.drawRRect(shape, ink);
  }
  final picture = recorder.endRecording();
  final physical = (64 * dpr).round();
  final image = await picture.toImage(physical, physical);
  try {
    final pixel = (await image.toByteData(
      format: ui.ImageByteFormat.rawStraightRgba,
    ))!;
    final mask = Uint8List(physical * physical);
    for (var i = 0; i < mask.length; ++i) {
      final rgba = pixel.getUint32(i * 4);
      expect(rgba, anyOf(0, 0x139de1ff));
      mask[i] = rgba & 255;
    }
    return mask;
  } finally {
    image.dispose();
    picture.dispose();
  }
}

void main() {
  test(
    'hard rounded rectangles keep their own corner and edge coverage',
    () async {
      final output = Platform.environment['INCULAR_HARD_RRECT_DIR'];
      if (output != null) Directory(output).createSync(recursive: true);
      for (final (name, dpr, x, y, radii) in [
        ('uniform', 1.0, 1.0, 1.0, [6.75, 6.75, 6.75, 6.75]),
        ('asymmetric', 1.0, 1.0, 1.0, [0.0, 10.0, 5.25, 2.5]),
        ('nonuniform-scale', 1.0, 1.125, 0.875, [0.0, 10.0, 5.25, 2.5]),
        ('asymmetric-2x', 2.0, 1.0, 1.0, [0.0, 10.0, 5.25, 2.5]),
        ('rotation', 1.0, 1.0, 1.0, [0.0, 10.0, 5.25, 2.5]),
        ('shear', 1.0, 1.0, 1.0, [0.0, 10.0, 5.25, 2.5]),
        ('reflection', 1.0, -1.0, 1.0, [0.0, 10.0, 5.25, 2.5]),
        ('rotation-2x', 2.0, 1.0, 1.0, [0.0, 10.0, 5.25, 2.5]),
      ]) {
        final shape = await capture(name, dpr, x, y, radii, false);
        final path = await capture(name, dpr, x, y, radii, true);
        expect(shape, contains(0), reason: name);
        expect(shape, contains(255), reason: name);
        expect(path, shape, reason: name);
        if (output != null)
          File('$output/$name.alpha8').writeAsBytesSync(shape);
      }
    },
  );
}
