import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

const beams = {
  'upper': [(37.7, 128.9), (9.8, 101.0), (100.4, 10.4), (156.2, 10.4)],
  'middle': [(156.2, 94.0), (100.4, 94.0), (78.5, 115.9), (106.4, 143.8)],
  'lower': [(79.5, 170.7), (100.4, 191.6), (156.2, 191.6), (107.4, 142.8)],
};

void main() {
  testWidgets('Isolated Flutter logo beams at the original golden size', (
    WidgetTester tester,
  ) async {
    await tester.runAsync(() async {
      for (final (phaseX, phaseY) in [(0.0, 0.0), (0.375, 0.125)]) {
        for (final MapEntry(:key, :value) in beams.entries) {
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder)
            ..translate(100 + phaseX, phaseY)
            ..scale(600 / 202)
            ..translate(18, 0);
          final path = ui.Path()..moveTo(value.first.$1, value.first.$2);
          for (final (x, y) in value.skip(1)) {
            path.lineTo(x, y);
          }
          canvas.drawPath(
            path..close(),
            ui.Paint()..color = const ui.Color(0xFFFFFFFF),
          );
          final picture = recorder.endRecording();
          try {
            final image = await picture.toImage(800, 600);
            try {
              final rgba = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              final alpha = Uint8List(800 * 600);
              for (int i = 0; i < alpha.length; i++) {
                alpha[i] = rgba.getUint8(4 * i + 3);
              }
              expect(alpha[0], 0);
              expect(alpha.contains(255), isTrue);
              expect(alpha.any((a) => a > 0 && a < 255), isTrue);
              File(
                'logo-beam-${phaseX == 0 ? "origin" : "shifted"}-$key.alpha8',
              ).writeAsBytesSync(alpha);
            } finally {
              image.dispose();
            }
          } finally {
            picture.dispose();
          }
        }
      }
      return true;
    });
  });
}
