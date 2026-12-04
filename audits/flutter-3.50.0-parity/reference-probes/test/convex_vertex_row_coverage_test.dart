import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'Small and wide convex paths share geometry at a fractional tip',
    (WidgetTester tester) async {
      final rows = await tester.runAsync(() async {
        final results = <String, List<List<int>>>{};
        for (final (name, apexX, height, slope) in [
          ('small', 50.4375, 10.0, 1.0),
          ('narrow', 50.4375, 15.5, 1.0),
          ('wide', 50.4375, 16.5, 1.0),
          ('wide-tall', 50.4375, 31.0, 1.0),
          ('short-mask', 50.125, 36.0, 0.22),
          ('large-mask', 50.125, 62.0, 0.22),
        ]) {
          const apexY = 4.25;
          final path = ui.Path()
            ..moveTo(apexX, apexY)
            ..lineTo(apexX + slope * height, apexY + height)
            ..lineTo(apexX - slope * height, apexY + height)
            ..close();
          final recorder = ui.PictureRecorder();
          final canvas = ui.Canvas(recorder);
          canvas.drawPath(path, ui.Paint()..color = const ui.Color(0xFFFFFFFF));
          final picture = recorder.endRecording();
          try {
            final image = await picture.toImage(100, 80);
            try {
              final rgba = (await image.toByteData(
                format: ui.ImageByteFormat.rawStraightRgba,
              ))!;
              results[name] = [
                for (int y = 4; y <= 7; y++)
                  [
                    for (int x = 46; x <= 54; x++)
                      rgba.getUint8((y * 100 + x) * 4 + 3),
                  ],
              ];
            } finally {
              image.dispose();
            }
          } finally {
            picture.dispose();
          }
        }
        return results;
      });
      expect(rows, isNotNull);
      final captured = rows!;
      expect(captured['small']![0][5], 4);
      expect(captured['wide']![0][5], 0);
      expect(captured['short-mask']![0][3], 2);
      expect(captured['large-mask']![0][3], 0);
      File('convex-vertex-row-coverage.json')
          .writeAsStringSync(jsonEncode(captured));
      File('convex-vertex-row-coverage.alpha8').writeAsBytesSync(
        captured.values
            .expand((rows) => rows)
            .expand((pixels) => pixels)
            .toList(),
      );
    },
  );
}
