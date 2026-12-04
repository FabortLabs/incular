import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const phases = [
  0.0,
  .0078125,
  .015625,
  .0234375,
  .03125,
  .046875,
  .0625,
  .09375,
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
  .90625,
  .921875,
  .9375,
  .96875,
  .984375,
];

void main() {
  for (final phaseY in [0.0, .125, .375, .9]) {
    testWidgets(
      'Alpha when a diagonal polygon has horizontal phase and y=$phaseY',
      (tester) async {
        final rows = await tester.runAsync(() async {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder);
          final white = ui.Paint()..color = const ui.Color(0xFFFFFFFF);
          for (var i = 0; i < phases.length; i++) {
            final dx = phases[i];
            final y = 14.0 * i + phaseY;
            canvas.drawPath(
              ui.Path()
                ..moveTo(4 + dx, y + 10)
                ..lineTo(12 + dx, y + 2)
                ..lineTo(20 + dx, y + 10)
                ..close(),
              white,
            );
          }
          final picture = recorder.endRecording();
          try {
            final image = await picture.toImage(24, 14 * phases.length);
            try {
              final rgba = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              return [
                for (var i = 0; i < phases.length; i++)
                  {
                    'phase': phases[i],
                    'alpha': [
                      for (final x in [6, 7, 8, 9, 14, 15, 16, 17, 18])
                        rgba.getUint8(((14 * i + 6) * 24 + x) * 4 + 3),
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
        expect(rows, isNotNull);
        expect(rows!, hasLength(phases.length));
        final quantizedY = (4 * phaseY).round() / 4;
        for (var i = 0; i < phases.length; i++) {
          final quantizedX = (16 * phases[i]).round() / 16;
          final expected = [
            for (final x in [6, 7, 8, 9, 14, 15, 16, 17, 18])
              edgeAlpha(x, quantizedX, quantizedY),
          ];
          expect(
            rows[i]['alpha'],
            expected,
            reason: 'horizontal phase ${phases[i]}',
          );
        }
        File('diagonal-polygon-horizontal-phase-$phaseY.json')
            .writeAsStringSync(jsonEncode(rows));
      },
    );
  }
}

int edgeAlpha(int x, double dx, double dy) {
  // Area of a unit pixel cut by either mirrored 45-degree half-plane.
  final t = math.min(x - 7.0 - dx, 16.0 + dx - x) - dy;
  final double outside = (1 + math.max(-1.0, t));
  final double inside = (1 - math.min(1.0, t));
  final area = t < 0 ? .5 * outside * outside : 1 - .5 * inside * inside;
  return (255 * area).round();
}
