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
  .875,
  .9,
  .9375,
];

void main() {
  testWidgets('Coverage on both 45-degree edges of filled triangles', (
    tester,
  ) async {
    final samples = await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      final paint = ui.Paint()..color = const ui.Color(0xFFFFFFFF);
      for (int i = 0; i < fractions.length; i++) {
        final start = 14 * i + fractions[i];
        canvas.drawPath(
          ui.Path()
            ..moveTo(4, start + 10)
            ..lineTo(12, start + 2)
            ..lineTo(20, start + 10)
            ..close(),
          paint,
        );
      }
      final picture = recorder.endRecording();
      try {
        final image = await picture.toImage(24, 14 * fractions.length);
        try {
          final raw = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          return [
            for (int i = 0; i < fractions.length; i++)
              {
                'fraction': fractions[i],
                'alpha': [
                  for (final x in [6, 7, 8, 9, 14, 15, 16, 17])
                    raw.getUint8(((14 * i + 6) * 24 + x) * 4 + 3),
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
    const expected = [
      [0, 128, 255, 255, 255, 255, 128, 0],
      [0, 128, 255, 255, 255, 255, 128, 0],
      [0, 72, 247, 255, 255, 247, 72, 0],
      [0, 72, 247, 255, 255, 247, 72, 0],
      [0, 72, 247, 255, 255, 247, 72, 0],
      [0, 32, 223, 255, 255, 223, 32, 0],
      [0, 32, 223, 255, 255, 223, 32, 0],
      [0, 8, 183, 255, 255, 183, 8, 0],
      [0, 8, 183, 255, 255, 183, 8, 0],
      [0, 0, 128, 255, 255, 128, 0, 0],
      [0, 0, 128, 255, 255, 128, 0, 0],
      [0, 0, 128, 255, 255, 128, 0, 0],
    ];
    expect(samples!, hasLength(expected.length));
    for (var i = 0; i < expected.length; i++) {
      expect(samples[i]['alpha'], expected[i], reason: 'fraction ${fractions[i]}');
    }
    File('diagonal-polygon-edge-coverage.json')
        .writeAsStringSync(jsonEncode(samples));
  });
}
