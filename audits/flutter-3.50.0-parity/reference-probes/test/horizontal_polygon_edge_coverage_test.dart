import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const fractions = [
  0.0,
  .0625,
  .125,
  .1875,
  .25,
  .375,
  .5,
  .625,
  .75,
  .8125,
  .875,
  .9,
  .9375,
  .96875,
];

void main() {
  for (final ratio in [1, 2]) {
    testWidgets('Subpixel polygon and rectangle fill edges at ${ratio}x', (
      tester,
    ) async {
      final samples = await tester.runAsync(() async {
        final recorder = ui.PictureRecorder();
        final canvas = ui.Canvas(recorder)..scale(ratio.toDouble());
        final white = ui.Paint()..color = const ui.Color(0xFFFFFFFF);
        for (var i = 0; i < fractions.length; i++) {
          final y = 12.0 * i + 2 + fractions[i];
          canvas.drawPath(
            ui.Path()
              ..moveTo(4, y)
              ..lineTo(24, y)
              ..lineTo(27, y + 5)
              ..lineTo(1, y + 5)
              ..close(),
            white,
          );
          canvas.drawRect(ui.Rect.fromLTWH(34, y, 20, 5), white);
        }
        final picture = recorder.endRecording();
        try {
          final image = await picture.toImage(
            60 * ratio,
            12 * fractions.length * ratio,
          );
          try {
            final raw = (await image.toByteData(
              format: ui.ImageByteFormat.rawStraightRgba,
            ))!;
            int alpha(int x, int y) =>
                raw.getUint8((y * image.width + x) * 4 + 3);
            return [
              for (int i = 0; i < fractions.length; i++)
                {
                  'fraction': fractions[i],
                  for (final (label, x) in [('polygon', 14), ('rect', 44)])
                    label: [
                      for (final y in [
                        2 * ratio - 1,
                        2 * ratio,
                        2 * ratio + 1,
                        7 * ratio - 1,
                        7 * ratio,
                        7 * ratio + 1,
                      ])
                        alpha(x * ratio, 12 * i * ratio + y),
                    ],
                },
            ];
          } finally {
            image.dispose();
          }
        } finally {
          picture.dispose();
        }
      });
      expect(samples, isNotNull);
      expect(samples!.first['polygon'], [0, 255, 255, 255, 0, 0]);
      expect(samples.first['rect'], [0, 255, 255, 255, 0, 0]);
      File('horizontal-polygon-edge-coverage-$ratio.json')
          .writeAsStringSync(jsonEncode(samples));
    });
  }
}
