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
  for (final ratio in [1, 2]) {
    testWidgets(
      'Coverage on both 45-degree edges of filled triangles at ${ratio}x',
      (tester) async {
        final samples = await tester.runAsync(() async {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder)..scale(ratio.toDouble());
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
            final image = await picture.toImage(
              24 * ratio,
              14 * fractions.length * ratio,
            );
            try {
              final raw = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              return [
                for (int i = 0; i < fractions.length; i++)
                  {
                    'fraction': fractions[i],
                    'alpha': [
                      for (final edge in [8 * ratio, 16 * ratio])
                        for (final x in [edge - 2, edge - 1, edge, edge + 1])
                          raw.getUint8(
                            ((14 * i * ratio + 6 * ratio) * 24 * ratio + x) *
                                    4 +
                                3,
                          ),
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
        const golden = [
          [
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
          ],
          [
            [0, 128, 255, 255, 255, 255, 128, 0],
            [0, 72, 247, 255, 255, 247, 72, 0],
            [0, 72, 247, 255, 255, 247, 72, 0],
            [0, 32, 223, 255, 255, 223, 32, 0],
            [0, 32, 223, 255, 255, 223, 32, 0],
            [0, 8, 183, 255, 255, 183, 8, 0],
            [0, 0, 128, 255, 255, 128, 0, 0],
            [0, 0, 72, 247, 247, 72, 0, 0],
            [0, 0, 32, 223, 223, 32, 0, 0],
            [0, 0, 8, 183, 183, 8, 0, 0],
            [0, 0, 8, 183, 183, 8, 0, 0],
            [0, 0, 0, 128, 128, 0, 0, 0],
          ],
        ];
        final expected = golden[ratio - 1];
        expect(samples!, hasLength(expected.length));
        for (var i = 0; i < expected.length; i++) {
          expect(
            samples[i]['alpha'],
            expected[i],
            reason: 'fraction ${fractions[i]}',
          );
        }
        File('diagonal-polygon-edge-coverage-$ratio.json')
            .writeAsStringSync(jsonEncode(samples));
      },
    );
  }

  testWidgets('A filled triangle keeps the requested clipping coverage', (
    tester,
  ) async {
    final rows = await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      final canvas = ui.Canvas(recorder);
      for (final (index, antialias) in [(0, false), (1, true)]) {
        canvas.save();
        canvas.translate(0, 14.0 * index);
        canvas.clipRect(
          const ui.Rect.fromLTWH(10.25, 1, 4.5, 11),
          doAntiAlias: antialias,
        );
        canvas.drawPath(
          ui.Path()
            ..moveTo(4, 10)
            ..lineTo(12, 2)
            ..lineTo(20, 10)
            ..close(),
          ui.Paint()..color = const ui.Color(0xFFFFFFFF),
        );
        canvas.restore();
      }
      final picture = recorder.endRecording();
      try {
        final image = await picture.toImage(24, 28);
        try {
          final rgba = (await image.toByteData(
            format: ui.ImageByteFormat.rawStraightRgba,
          ))!;
          return [
            for (final y in [8, 22])
              [
                for (final x in [9, 10, 11, 13, 14, 15])
                  rgba.getUint8((24 * y + x) * 4 + 3),
              ],
          ];
        } finally {
          image.dispose();
        }
      } finally {
        picture.dispose();
      }
    });
    expect(rows, isNotNull);
    expect(rows!.first, [0, 255, 255, 255, 255, 0]);
    // Fractional clips weigh only the alpha of the opaque path.
    expect(rows.last, [0, 191, 255, 255, 191, 0]);
  });
}
