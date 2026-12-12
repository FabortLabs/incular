// Writes the pinned Flutter alpha plane for each rectangle phase and fill rule.
// The native coverage test embeds the planes in their manifest order.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const cases = [
  (2.25, 2.25, 10.25, 10.25, 6.25, 6.25, 14.25, 14.25),
  (
    1.1328125,
    2.18359375,
    10.28125,
    11.9375,
    6.3984375,
    6.7421875,
    14.48828125,
    15.66796875,
  ),
  (2.0390625, 2.123, 10.85546875, 11.881, 3.0625, 6.125, 14.25, 14.375),
  (5.9453125, 1.5, 13.03125, 10.5, 2.75, 2.9375, 6.33203125, 11.25),
  (1.125, 2.125, 9.5, 8.5625, 6.0, 8.375, 14.0625, 15.875),
  (4.125, 4.125, 14.5, 12.75, 4.1875, 3.875, 15.25, 11.875),
  (0.125, 0.125, 9.5, 9.875, 5.625, 3.875, 14.125, 13.125),
  (-1.125, -0.125, 9.309, 10.68, 6.337, 6.229, 19.125, 14.128),
  (2.125, 4.125, 12.0, 10.0625, 7.75, 10.03125, 13.625, 17.375),
  (2.125, 5.25, 12.37, 5.375, 7.75, 5.3125, 13.625, 17.375),
  (1.1875, 2.125, 15.3, 15.875, 4.35, 5.1875, 10.02, 11.67),
  (4.35, 5.1875, 10.02, 11.67, 1.1875, 2.125, 15.3, 15.875),
  (2.25, 2.25, 6.25, 10.25, 6.75, 3.05, 12.125, 11.875),
  (2.25, 2.25, 6.25, 10.25, 6.25, 3.05, 12.125, 11.875),
  (2.25, 2.25, 8.25, 4.03125, 3.25, 4.09375, 10.375, 12.125),
  (2.25, 2.25, 12.25, 10.25, 2.25, 3.05, 8.125, 9.875),
  (2.001, 2.001, 6.499, 15.875, 6.5, 3.001, 11.051, 10.7),
  (2.25, 4.25, 6.25, 6.25, 6.375, 6.375, 12.125, 11.875),
];

void main() {
  testWidgets('Read back paired rectangle clips across subpixel phases', (
    tester,
  ) async {
    final path = Platform.environment['INCULAR_RECT_SWEEP_OUTPUT']!;
    final metadata = StringBuffer();
    await tester.runAsync(() async {
      for (var i = 0; i < cases.length; i++) {
        final (ax0, ay0, ax1, ay1, bx0, by0, bx1, by1) = cases[i];
        for (final xor in [false, true]) {
          final p = ui.Path()
            ..fillType = xor ? ui.PathFillType.evenOdd : ui.PathFillType.nonZero
            ..addRect(ui.Rect.fromLTRB(ax0, ay0, ax1, ay1))
            ..addRect(ui.Rect.fromLTRB(bx0, by0, bx1, by1));
          final recorder = ui.PictureRecorder();
          ui.Canvas(recorder)
            ..clipPath(p)
            ..drawPaint(ui.Paint()..color = const ui.Color(0xffffffff));
          final picture = recorder.endRecording();
          final image = await picture.toImage(18, 18);
          final data = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          final name = 'flutter.$i.${xor ? 'xor' : 'union'}.alpha';
          File('$path/$name').writeAsBytesSync([
            for (var pixel = 0; pixel < 324; ++pixel)
              data.getUint8(4 * pixel + 3),
          ]);
          metadata.writeln(
            '$name $ax0 $ay0 $ax1 $ay1 $bx0 $by0 $bx1 $by1 ${xor ? 1 : 0}',
          );
          image.dispose();
          picture.dispose();
        }
      }
      File('$path/cases.txt').writeAsStringSync(metadata.toString());
    });
  });
}
